// SPDX-License-Identifier: MIT
//! Implements the Language Server Protocol frontend (`tersely lsp`) over standard I/O.

mod convert;
mod position;
mod state;

use std::error::Error as StdError;
use std::path::PathBuf;

use clap::Args;
use lsp_server::{Connection, Message, Notification, Request, RequestId, Response};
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

use crate::config::project_root;
use crate::paths::resolve_path;

use convert::FIX_ALL_KIND;
use position::{PositionEncoding, uri_to_path};
use state::{ServerOptions, ServerState};

const ERR_METHOD_NOT_FOUND: i32 = -32601;
const ERR_INVALID_PARAMS: i32 = -32602;
const ERR_INTERNAL: i32 = -32603;

/// Command-line options for `tersely lsp`.
#[derive(Args, Clone, Debug, Default)]
pub struct LspArgs {
    /// Read settings from PATH instead of discovering configuration.
    #[arg(long, value_name = "PATH")]
    pub config: Option<PathBuf>,
    /// Ignore configuration files and use defaults.
    #[arg(long)]
    pub isolated: bool,
}

/// Runs the Tersely LSP server over standard input and output until exit.
pub fn run_stdio(args: &LspArgs) -> Result<(), Box<dyn StdError>> {
    let (connection, io_threads) = Connection::stdio();
    let options = ServerOptions { config: args.config.clone(), isolated: args.isolated };
    let res = run_connection(&connection, options);
    drop(connection);
    io_threads.join()?;
    res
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

fn register_watched_files(connection: &Connection) {
    let watchers = [".tersely.toml", "pyproject.toml", "tersely-suppressions.json"]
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

fn handle_request(connection: &Connection, state: &mut ServerState, req: Request) {
    match req.method.as_str() {
        CodeActionRequest::METHOD => match req.extract::<lsp_types::CodeActionParams>(CodeActionRequest::METHOD) {
            Ok((id, params)) => match state.code_actions(&params) {
                Ok(actions) => send_message(connection, Response::new_ok(id, actions).into()),
                Err(err) => send_message(connection, Response::new_err(id, ERR_INTERNAL, err.to_string()).into()),
            },
            Err(lsp_server::ExtractError::JsonError { error, .. }) => {
                send_log(connection, MessageType::WARNING, format!("invalid codeAction params: {error}"));
            }
            Err(lsp_server::ExtractError::MethodMismatch(_)) => {}
        },
        HoverRequest::METHOD => match req.extract::<lsp_types::HoverParams>(HoverRequest::METHOD) {
            Ok((id, params)) => {
                let hover = state.hover(&params);
                send_message(connection, Response::new_ok(id, hover).into());
            }
            Err(lsp_server::ExtractError::JsonError { error, .. }) => {
                send_log(connection, MessageType::WARNING, format!("invalid hover params: {error}"));
            }
            Err(lsp_server::ExtractError::MethodMismatch(_)) => {}
        },
        other => {
            let msg = format!("unsupported request method: {other}");
            send_message(connection, Response::new_err(req.id, ERR_METHOD_NOT_FOUND, msg).into());
        }
    }
}

fn handle_notification(connection: &Connection, state: &mut ServerState, not: Notification) -> bool {
    match not.method.as_str() {
        Exit::METHOD => return true,
        DidOpenTextDocument::METHOD => {
            if let Ok(params) = not.extract::<lsp_types::DidOpenTextDocumentParams>(DidOpenTextDocument::METHOD) {
                let doc = params.text_document;
                let (diags, warning) = state.check_and_store(doc.uri.clone(), doc.text, doc.version);
                if let Some(msg) = warning {
                    send_log(connection, MessageType::WARNING, msg);
                }
                publish_diagnostics(connection, doc.uri, diags, Some(doc.version));
            }
        }
        DidChangeTextDocument::METHOD => {
            if let Ok(params) = not.extract::<lsp_types::DidChangeTextDocumentParams>(DidChangeTextDocument::METHOD)
                && let Some(change) = params.content_changes.into_iter().last()
            {
                let uri = params.text_document.uri;
                let version = params.text_document.version;
                let (diags, warning) = state.check_and_store(uri.clone(), change.text, version);
                if let Some(msg) = warning {
                    send_log(connection, MessageType::WARNING, msg);
                }
                publish_diagnostics(connection, uri, diags, Some(version));
            }
        }
        DidSaveTextDocument::METHOD => {
            if let Ok(params) = not.extract::<lsp_types::DidSaveTextDocumentParams>(DidSaveTextDocument::METHOD) {
                let uri = params.text_document.uri;
                if state.is_config_or_baseline(&uri) {
                    let reloaded = state.reload_workspace();
                    for msg in reloaded.warnings {
                        send_log(connection, MessageType::WARNING, msg);
                    }
                    for (doc_uri, version, diags) in reloaded.updates {
                        publish_diagnostics(connection, doc_uri, diags, Some(version));
                    }
                } else if let Some(text) = params.text {
                    let version = state.document_version(&uri).unwrap_or(0);
                    let (diags, warning) = state.check_and_store(uri.clone(), text, version);
                    if let Some(msg) = warning {
                        send_log(connection, MessageType::WARNING, msg);
                    }
                    publish_diagnostics(connection, uri, diags, Some(version));
                } else if let Some((version, diags, warning)) = state.recheck_open(&uri) {
                    if let Some(msg) = warning {
                        send_log(connection, MessageType::WARNING, msg);
                    }
                    publish_diagnostics(connection, uri, diags, Some(version));
                }
            }
        }
        DidCloseTextDocument::METHOD => {
            if let Ok(params) = not.extract::<lsp_types::DidCloseTextDocumentParams>(DidCloseTextDocument::METHOD) {
                let uri = params.text_document.uri;
                state.close_document(&uri);
                publish_diagnostics(connection, uri, Vec::new(), None);
            }
        }
        DidChangeWatchedFiles::METHOD => {
            if let Ok(params) = not.extract::<lsp_types::DidChangeWatchedFilesParams>(DidChangeWatchedFiles::METHOD)
                && params.changes.iter().any(|ev| state.is_config_or_baseline(&ev.uri))
            {
                let reloaded = state.reload_workspace();
                for msg in reloaded.warnings {
                    send_log(connection, MessageType::WARNING, msg);
                }
                for (doc_uri, version, diags) in reloaded.updates {
                    publish_diagnostics(connection, doc_uri, diags, Some(version));
                }
            }
        }
        _ => {}
    }
    false
}

fn run_connection(connection: &Connection, options: ServerOptions) -> Result<(), Box<dyn StdError>> {
    let (init_id, raw_params) = connection.initialize_start()?;
    let init_params: InitializeParams = match serde_json::from_value(raw_params) {
        Ok(params) => params,
        Err(err) => {
            let resp = Response::new_err(init_id, ERR_INVALID_PARAMS, format!("invalid initialize params: {err}"));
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
            run_connection(&server_conn, ServerOptions::default()).map_err(|err| io::Error::other(err.to_string()))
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
