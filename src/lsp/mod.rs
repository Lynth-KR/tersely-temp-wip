// SPDX-License-Identifier: MIT
//! This module implements the Language Server Protocol frontend (`tersely lsp`) over standard I/O.

mod convert;
mod position;
mod state;

use std::error::Error as StdError;
use std::path::PathBuf;

use lsp_server::{Connection, ErrorCode, Message, Notification, Request, RequestId, Response};
use lsp_types::notification::{
    DidChangeTextDocument, DidChangeWatchedFiles, DidCloseTextDocument, DidOpenTextDocument, DidSaveTextDocument, Exit,
    LogMessage, Notification as _, PublishDiagnostics,
};
use lsp_types::request::{CodeActionRequest, HoverRequest, RegisterCapability, Request as _};
use lsp_types::{
    CodeActionKind, CodeActionOptions, CodeActionProviderCapability, Diagnostic,
    DidChangeWatchedFilesRegistrationOptions, FileSystemWatcher, GlobPattern, HoverProviderCapability,
    InitializeParams, LogMessageParams, MessageType, PublishDiagnosticsParams, Registration, RegistrationParams,
    ServerCapabilities, ServerInfo, TextDocumentSyncCapability, TextDocumentSyncKind, TextDocumentSyncOptions,
    TextDocumentSyncSaveOptions, Uri,
};

use crate::baseline;
use crate::config::{CONFIG_FILE, ConfigArgs, PYPROJECT_FILE, project_root};
use crate::error::Error;
use crate::paths::resolve_path;

use convert::FIX_ALL_KIND;
use position::{PositionEncoding, uri_to_path};
use state::{Checked, ReloadOutcome, ServerState};

/// `WATCHED` lists the files whose change reloads the settings.
const WATCHED: [&str; 3] = [CONFIG_FILE, PYPROJECT_FILE, baseline::DEFAULT_FILE];

/// Runs the Tersely LSP server over standard input and output until exit.
pub fn run_stdio(settings: &ConfigArgs) -> Result<(), Error> {
    let (connection, io_threads) = Connection::stdio();
    let res = run_connection(&connection, settings.clone());
    drop(connection);
    io_threads.join().map_err(|err| Error::lsp(err.to_string()))?;
    res.map_err(|err| Error::lsp(err.to_string()))
}

#[expect(deprecated, reason = "fallback for older LSP clients that only send rootUri")]
fn workspace_root(init_params: &InitializeParams) -> PathBuf {
    if let Some(folders) = &init_params.workspace_folders
        && let Some(first) = folders.first()
        && let Some(path) = uri_to_path(&first.uri)
    {
        return resolve_path(&path);
    }
    if let Some(uri) = &init_params.root_uri
        && let Some(path) = uri_to_path(uri)
    {
        return resolve_path(&path);
    }
    resolve_path(&project_root())
}

fn server_capabilities(encoding: PositionEncoding) -> ServerCapabilities {
    let sync = TextDocumentSyncOptions {
        open_close: Some(true),
        change: Some(TextDocumentSyncKind::FULL),
        save: Some(TextDocumentSyncSaveOptions::Supported(true)),
        ..TextDocumentSyncOptions::default()
    };
    let code_actions = CodeActionOptions {
        code_action_kinds: Some(vec![CodeActionKind::QUICKFIX, CodeActionKind::new(FIX_ALL_KIND)]),
        ..CodeActionOptions::default()
    };
    ServerCapabilities {
        position_encoding: Some(encoding.as_lsp()),
        text_document_sync: Some(TextDocumentSyncCapability::Options(sync)),
        hover_provider: Some(HoverProviderCapability::Simple(true)),
        code_action_provider: Some(CodeActionProviderCapability::Options(code_actions)),
        ..ServerCapabilities::default()
    }
}

#[expect(clippy::as_conversions, reason = "lsp_server gives no conversion from ErrorCode to its i32 value")]
fn error_code(code: ErrorCode) -> i32 {
    code as i32
}

fn send_message(connection: &Connection, message: Message) {
    let _ = connection.sender.send(message);
}

fn send_log(connection: &Connection, typ: MessageType, message: String) {
    let notification = Notification::new(LogMessage::METHOD.to_string(), LogMessageParams { typ, message });
    send_message(connection, notification.into());
}

fn publish_diagnostics(connection: &Connection, uri: Uri, diagnostics: Vec<Diagnostic>, version: Option<i32>) {
    let params = PublishDiagnosticsParams::new(uri, diagnostics, version);
    let notification = Notification::new(PublishDiagnostics::METHOD.to_string(), params);
    send_message(connection, notification.into());
}

/// Logs the warning of a check, then publishes its `Diagnostic` values of the document at `version`.
fn publish_checked(connection: &Connection, uri: Uri, checked: Checked) {
    if let Some(msg) = checked.warning {
        send_log(connection, MessageType::WARNING, msg);
    }
    publish_diagnostics(connection, uri, checked.diagnostics, Some(checked.version));
}

/// Logs the warnings of a reload, then publishes the `Diagnostic` values of each open document.
fn publish_reload(connection: &Connection, reloaded: ReloadOutcome) {
    for msg in reloaded.warnings {
        send_log(connection, MessageType::WARNING, msg);
    }
    for (uri, checked) in reloaded.updates {
        publish_diagnostics(connection, uri, checked.diagnostics, Some(checked.version));
    }
}

fn register_watched_files(connection: &Connection) {
    let watchers = WATCHED
        .into_iter()
        .map(|name| FileSystemWatcher { glob_pattern: GlobPattern::String(format!("**/{name}")), kind: None })
        .collect();
    let options = match serde_json::to_value(DidChangeWatchedFilesRegistrationOptions { watchers }) {
        Ok(value) => value,
        Err(err) => {
            send_log(connection, MessageType::WARNING, format!("failed to build file watcher options: {err}"));
            return;
        }
    };
    let registration = Registration {
        id: "tersely-config-watcher".to_string(),
        method: DidChangeWatchedFiles::METHOD.to_string(),
        register_options: Some(options),
    };
    let request = Request::new(
        RequestId::from("tersely-watch-config".to_string()),
        RegisterCapability::METHOD.to_string(),
        RegistrationParams { registrations: vec![registration] },
    );
    send_message(connection, request.into());
}

/// Reads the parameters of `req`, and logs a warning that names `what` when they do not fit the method.
fn request_params<R: lsp_types::request::Request>(
    connection: &Connection,
    req: Request,
    what: &str,
) -> Option<(RequestId, R::Params)> {
    match req.extract::<R::Params>(R::METHOD) {
        Ok(found) => Some(found),
        Err(lsp_server::ExtractError::JsonError { error, .. }) => {
            send_log(connection, MessageType::WARNING, format!("invalid {what} params: {error}"));
            None
        }
        Err(lsp_server::ExtractError::MethodMismatch(_)) => None,
    }
}

fn handle_request(connection: &Connection, state: &mut ServerState, req: Request) {
    match req.method.as_str() {
        CodeActionRequest::METHOD => {
            if let Some((id, params)) = request_params::<CodeActionRequest>(connection, req, "codeAction") {
                let response = match state.code_actions(&params) {
                    Ok(actions) => Response::new_ok(id, actions),
                    Err(err) => Response::new_err(id, error_code(ErrorCode::InternalError), err.to_string()),
                };
                send_message(connection, response.into());
            }
        }
        HoverRequest::METHOD => {
            if let Some((id, params)) = request_params::<HoverRequest>(connection, req, "hover") {
                send_message(connection, Response::new_ok(id, state.hover(&params)).into());
            }
        }
        other => {
            let msg = format!("unsupported request method: {other}");
            send_message(connection, Response::new_err(req.id, error_code(ErrorCode::MethodNotFound), msg).into());
        }
    }
}

/// Reads the parameters of `not`, and logs a warning when they do not fit the method.
fn notification_params<N: lsp_types::notification::Notification>(
    connection: &Connection,
    not: Notification,
) -> Option<N::Params> {
    match not.extract::<N::Params>(N::METHOD) {
        Ok(params) => Some(params),
        Err(err) => {
            send_log(connection, MessageType::WARNING, format!("invalid {} params: {err}", N::METHOD));
            None
        }
    }
}

fn handle_notification(connection: &Connection, state: &mut ServerState, not: Notification) -> bool {
    match not.method.as_str() {
        Exit::METHOD => return true,
        DidOpenTextDocument::METHOD => {
            if let Some(params) = notification_params::<DidOpenTextDocument>(connection, not) {
                let doc = params.text_document;
                let checked = state.check_and_store(doc.uri.clone(), doc.text, doc.version);
                publish_checked(connection, doc.uri, checked);
            }
        }
        DidChangeTextDocument::METHOD => {
            if let Some(params) = notification_params::<DidChangeTextDocument>(connection, not)
                && let Some(change) = params.content_changes.into_iter().last()
            {
                let uri = params.text_document.uri;
                let version = params.text_document.version;
                let checked = state.check_and_store(uri.clone(), change.text, version);
                publish_checked(connection, uri, checked);
            }
        }
        DidSaveTextDocument::METHOD => {
            if let Some(params) = notification_params::<DidSaveTextDocument>(connection, not) {
                let uri = params.text_document.uri;
                if state.is_config_or_baseline(&uri) {
                    publish_reload(connection, state.reload_workspace());
                } else if let Some(text) = params.text {
                    let version = state.document_version(&uri).unwrap_or(0);
                    let checked = state.check_and_store(uri.clone(), text, version);
                    publish_checked(connection, uri, checked);
                } else if let Some(checked) = state.recheck_open(&uri) {
                    publish_checked(connection, uri, checked);
                }
            }
        }
        DidCloseTextDocument::METHOD => {
            if let Some(params) = notification_params::<DidCloseTextDocument>(connection, not) {
                let uri = params.text_document.uri;
                state.close_document(&uri);
                publish_diagnostics(connection, uri, Vec::new(), None);
            }
        }
        DidChangeWatchedFiles::METHOD => {
            if let Some(params) = notification_params::<DidChangeWatchedFiles>(connection, not)
                && params.changes.iter().any(|ev| state.is_config_or_baseline(&ev.uri))
            {
                publish_reload(connection, state.reload_workspace());
            }
        }
        _ => {}
    }
    false
}

fn run_connection(connection: &Connection, options: ConfigArgs) -> Result<(), Box<dyn StdError>> {
    let (init_id, raw_params) = connection.initialize_start()?;
    let init_params: InitializeParams = match serde_json::from_value(raw_params) {
        Ok(params) => params,
        Err(err) => {
            let resp = Response::new_err(
                init_id,
                error_code(ErrorCode::InvalidParams),
                format!("invalid initialize params: {err}"),
            );
            send_message(connection, resp.into());
            return Err(Box::new(err));
        }
    };

    let client_encodings = init_params.capabilities.general.as_ref().and_then(|g| g.position_encodings.as_deref());
    let encoding = PositionEncoding::negotiate(client_encodings);
    let root = workspace_root(&init_params);

    let init_result = serde_json::json!({
        "capabilities": server_capabilities(encoding),
        "serverInfo": ServerInfo {
            name: "tersely".to_string(),
            version: Some(env!("CARGO_PKG_VERSION").to_string()),
        },
    });
    connection.initialize_finish(init_id, init_result)?;

    let (mut state, startup_warnings) = ServerState::new(root, options, encoding);
    for msg in startup_warnings {
        send_log(connection, MessageType::WARNING, msg);
    }

    let wants_watch_reg = init_params
        .capabilities
        .workspace
        .as_ref()
        .and_then(|ws| ws.did_change_watched_files.as_ref())
        .and_then(|cap| cap.dynamic_registration)
        == Some(true);
    if wants_watch_reg {
        register_watched_files(connection);
    }

    for msg in &connection.receiver {
        match msg {
            Message::Request(req) => {
                if connection.handle_shutdown(&req)? {
                    break;
                }
                handle_request(connection, &mut state, req);
            }
            Message::Notification(not) => {
                if handle_notification(connection, &mut state, not) {
                    break;
                }
            }
            Message::Response(_) => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io;
    use std::path::Path;
    use std::thread::JoinHandle;
    use std::time::Duration;

    use lsp_types::notification::Initialized;
    use lsp_types::request::{Initialize, Shutdown};
    use lsp_types::{
        ClientCapabilities, CodeActionContext, CodeActionOrCommand, CodeActionParams, DiagnosticSeverity,
        DidChangeTextDocumentParams, DidChangeWatchedFilesClientCapabilities, DidChangeWatchedFilesParams,
        DidCloseTextDocumentParams, DidOpenTextDocumentParams, FileChangeType, FileEvent, Hover, HoverContents,
        HoverParams, InitializedParams, NumberOrString, PartialResultParams, Position, PositionEncodingKind, Range,
        TextDocumentContentChangeEvent, TextDocumentIdentifier, TextDocumentItem, TextDocumentPositionParams,
        VersionedTextDocumentIdentifier, WorkDoneProgressParams, WorkspaceClientCapabilities, WorkspaceFolder,
    };

    use super::*;

    fn file_uri(path: &Path) -> Result<Uri, Box<dyn StdError>> {
        let url = url::Url::from_file_path(path).map_err(|()| format!("non-absolute path: {}", path.display()))?;
        Ok(url.as_str().parse::<Uri>()?)
    }

    fn recv_timeout(conn: &Connection) -> Result<Message, Box<dyn StdError>> {
        Ok(conn.receiver.recv_timeout(Duration::from_secs(10))?)
    }

    fn recv_diagnostics(conn: &Connection, expected_uri: &Uri) -> Result<PublishDiagnosticsParams, Box<dyn StdError>> {
        loop {
            match recv_timeout(conn)? {
                Message::Notification(not) if not.method == PublishDiagnostics::METHOD => {
                    let params = not.extract::<PublishDiagnosticsParams>(PublishDiagnostics::METHOD)?;
                    if &params.uri == expected_uri {
                        return Ok(params);
                    }
                }
                Message::Notification(_) => {}
                other => return Err(format!("expected publishDiagnostics notification, got {other:?}").into()),
            }
        }
    }

    struct TestServer {
        client: Connection,
        handle: JoinHandle<io::Result<()>>,
        caps: ServerCapabilities,
    }

    fn start_test_server(
        root_uri: Uri,
        capabilities: ClientCapabilities,
        watch_registration: bool,
    ) -> Result<TestServer, Box<dyn StdError>> {
        let (client_conn, server_conn) = Connection::memory();
        let server_handle = std::thread::spawn(move || {
            run_connection(&server_conn, ConfigArgs::default()).map_err(|err| io::Error::other(err.to_string()))
        });

        let init_params = InitializeParams {
            workspace_folders: Some(vec![WorkspaceFolder { uri: root_uri, name: "workspace".to_string() }]),
            capabilities,
            ..InitializeParams::default()
        };
        send_message(
            &client_conn,
            Request::new(RequestId::from(1), Initialize::METHOD.to_string(), init_params).into(),
        );
        let Message::Response(init_resp) = recv_timeout(&client_conn)? else {
            return Err("expected initialize response".into());
        };
        assert_eq!(init_resp.id, RequestId::from(1));
        let init_val = init_resp.response_result.map_err(|err| err.message)?;
        let server_caps: ServerCapabilities = serde_json::from_value(init_val["capabilities"].clone())?;

        send_message(&client_conn, Notification::new(Initialized::METHOD.to_string(), InitializedParams {}).into());
        if watch_registration {
            let Message::Request(reg_req) = recv_timeout(&client_conn)? else {
                return Err("expected registerCapability request".into());
            };
            assert_eq!(reg_req.method, RegisterCapability::METHOD);
            send_message(&client_conn, Response::new_ok(reg_req.id, ()).into());
        }
        Ok(TestServer { client: client_conn, handle: server_handle, caps: server_caps })
    }

    fn open_document(conn: &Connection, uri: &Uri, language_id: &str, version: i32, text: &str) {
        send_message(
            conn,
            Notification::new(
                DidOpenTextDocument::METHOD.to_string(),
                DidOpenTextDocumentParams {
                    text_document: TextDocumentItem::new(
                        uri.clone(),
                        language_id.to_string(),
                        version,
                        text.to_string(),
                    ),
                },
            )
            .into(),
        );
    }

    fn shutdown_test_server(
        client_conn: &Connection,
        server_handle: JoinHandle<io::Result<()>>,
    ) -> Result<(), Box<dyn StdError>> {
        send_message(client_conn, Request::new(RequestId::from(99), Shutdown::METHOD.to_string(), ()).into());
        let Message::Response(shutdown_resp) = recv_timeout(client_conn)? else {
            return Err("expected shutdown response".into());
        };
        assert_eq!(shutdown_resp.id, RequestId::from(99));
        send_message(client_conn, Notification::new(Exit::METHOD.to_string(), ()).into());
        let joined = server_handle.join().map_err(|_| "server thread panicked")?;
        joined?;
        Ok(())
    }

    #[test]
    fn a_notification_with_malformed_params_is_logged() -> Result<(), Box<dyn StdError>> {
        let tmp = tempfile::tempdir()?;
        let root = resolve_path(tmp.path());
        let server = start_test_server(file_uri(&root)?, ClientCapabilities::default(), false)?;
        send_message(
            &server.client,
            Notification { method: DidOpenTextDocument::METHOD.to_string(), params: serde_json::json!({}) }.into(),
        );
        loop {
            match recv_timeout(&server.client)? {
                Message::Notification(not) if not.method == LogMessage::METHOD => {
                    let params = not.extract::<LogMessageParams>(LogMessage::METHOD)?;
                    assert!(params.message.starts_with("invalid textDocument/didOpen params"), "{}", params.message);
                    break;
                }
                Message::Notification(_) => {}
                other => return Err(format!("expected a log message, got {other:?}").into()),
            }
        }
        shutdown_test_server(&server.client, server.handle)
    }

    #[test]
    fn lsp_e2e_diagnostics_hover_and_change() -> Result<(), Box<dyn StdError>> {
        let tmp = tempfile::tempdir()?;
        let root = resolve_path(tmp.path());
        let py_uri = file_uri(&root.join("sample.py"))?;

        let server = start_test_server(file_uri(&root)?, ClientCapabilities::default(), false)?;
        assert_eq!(server.caps.position_encoding, Some(PositionEncodingKind::UTF16));
        assert_eq!(server.caps.hover_provider, Some(HoverProviderCapability::Simple(true)));

        open_document(&server.client, &py_uri, "python", 1, "# 한글 should work. Second.\n");
        let py_diags = recv_diagnostics(&server.client, &py_uri)?;
        assert_eq!(py_diags.version, Some(1));
        let modal_diag = py_diags
            .diagnostics
            .iter()
            .find(|d| d.code == Some(NumberOrString::String("Modals".to_string())))
            .ok_or("missing Modals diagnostic")?;
        assert_eq!(modal_diag.source.as_deref(), Some("tersely"));
        assert_eq!(modal_diag.severity, Some(DiagnosticSeverity::ERROR));
        assert_eq!(modal_diag.range, Range::new(Position::new(0, 5), Position::new(0, 25)));

        send_message(
            &server.client,
            Request::new(
                RequestId::from(2),
                HoverRequest::METHOD.to_string(),
                HoverParams {
                    text_document_position_params: TextDocumentPositionParams::new(
                        TextDocumentIdentifier::new(py_uri.clone()),
                        Position::new(0, 6),
                    ),
                    work_done_progress_params: WorkDoneProgressParams::default(),
                },
            )
            .into(),
        );
        let Message::Response(hover_resp) = recv_timeout(&server.client)? else {
            return Err("expected hover response".into());
        };
        let hover: Option<Hover> = serde_json::from_value(hover_resp.response_result.map_err(|err| err.message)?)?;
        let hover = hover.ok_or("expected non-empty hover")?;
        let HoverContents::Markup(content) = hover.contents else {
            return Err("expected markup hover contents".into());
        };
        assert!(content.value.contains("Modals"));
        assert!(content.value.contains("Not this:"));
        assert!(content.value.contains("This:"));

        send_message(
            &server.client,
            Notification::new(
                DidChangeTextDocument::METHOD.to_string(),
                DidChangeTextDocumentParams {
                    text_document: VersionedTextDocumentIdentifier::new(py_uri.clone(), 2),
                    content_changes: vec![TextDocumentContentChangeEvent {
                        range: None,
                        range_length: None,
                        text: "# Parse the header.\n".to_string(),
                    }],
                },
            )
            .into(),
        );
        let cleared = recv_diagnostics(&server.client, &py_uri)?;
        assert_eq!(cleared.version, Some(2));
        assert_eq!(cleared.diagnostics, Vec::new());

        shutdown_test_server(&server.client, server.handle)
    }

    #[test]
    fn lsp_e2e_code_actions_watched_config_reload_and_close() -> Result<(), Box<dyn StdError>> {
        let tmp = tempfile::tempdir()?;
        let root = resolve_path(tmp.path());
        let cfg_path = root.join(".tersely.toml");
        let md_uri = file_uri(&root.join("notes.md"))?;
        let cfg_uri = file_uri(&cfg_path)?;

        let client_caps = ClientCapabilities {
            workspace: Some(WorkspaceClientCapabilities {
                did_change_watched_files: Some(DidChangeWatchedFilesClientCapabilities {
                    dynamic_registration: Some(true),
                    relative_pattern_support: None,
                }),
                ..WorkspaceClientCapabilities::default()
            }),
            ..ClientCapabilities::default()
        };
        let server = start_test_server(file_uri(&root)?, client_caps, true)?;

        open_document(&server.client, &md_uri, "markdown", 1, "- Run audit. Check output.\n");
        let md_initial = recv_diagnostics(&server.client, &md_uri)?;
        assert!(!md_initial.diagnostics.iter().any(|d| d.code == Some(NumberOrString::String("Terms".to_string()))));

        fs::write(&cfg_path, "[terms]\ncheck = [\"audit\"]\n")?;
        send_message(
            &server.client,
            Notification::new(
                DidChangeWatchedFiles::METHOD.to_string(),
                DidChangeWatchedFilesParams { changes: vec![FileEvent::new(cfg_uri, FileChangeType::CHANGED)] },
            )
            .into(),
        );
        let md_reloaded = recv_diagnostics(&server.client, &md_uri)?;
        assert!(md_reloaded.diagnostics.iter().any(|d| d.code == Some(NumberOrString::String("Terms".to_string()))));

        send_message(
            &server.client,
            Request::new(
                RequestId::from(3),
                CodeActionRequest::METHOD.to_string(),
                CodeActionParams {
                    text_document: TextDocumentIdentifier::new(md_uri.clone()),
                    range: Range::new(Position::new(0, 0), Position::new(0, 26)),
                    context: CodeActionContext::default(),
                    work_done_progress_params: WorkDoneProgressParams::default(),
                    partial_result_params: PartialResultParams::default(),
                },
            )
            .into(),
        );
        let Message::Response(ca_resp) = recv_timeout(&server.client)? else {
            return Err("expected codeAction response".into());
        };
        let actions: Vec<CodeActionOrCommand> =
            serde_json::from_value(ca_resp.response_result.map_err(|err| err.message)?)?;
        assert!(actions.iter().any(|item| matches!(
            item,
            CodeActionOrCommand::CodeAction(ca)
                if ca.title == "Fix layout with Tersely" && ca.is_preferred == Some(true)
        )));
        assert!(actions.iter().any(|item| matches!(
            item,
            CodeActionOrCommand::CodeAction(ca)
                if ca.title == "Replace with 'check' (Tersely Terms)" && ca.is_preferred == Some(false)
        )));
        assert!(actions.iter().any(|item| matches!(
            item,
            CodeActionOrCommand::CodeAction(ca)
                if ca.kind.as_ref().map(CodeActionKind::as_str) == Some(FIX_ALL_KIND)
        )));

        send_message(
            &server.client,
            Notification::new(
                DidCloseTextDocument::METHOD.to_string(),
                DidCloseTextDocumentParams { text_document: TextDocumentIdentifier::new(md_uri.clone()) },
            )
            .into(),
        );
        let closed_md = recv_diagnostics(&server.client, &md_uri)?;
        assert_eq!(closed_md.diagnostics, Vec::new());

        shutdown_test_server(&server.client, server.handle)
    }
}
