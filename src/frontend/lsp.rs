// SPDX-License-Identifier: MIT
//! This module implements the Language Server Protocol frontend (`tersely lsp`) over standard I/O.

mod convert;
mod position;
mod state;

use std::error::Error as StdError;
use std::path::{Path, PathBuf};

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

use crate::infra::paths::resolve_path;
use crate::outcome::error::Error;
use crate::project::{VSCODE_SETTINGS, project_root};
use crate::settings::baseline;
use crate::settings::config::{CONFIG_FILE, ConfigArgs, PYPROJECT_FILE};

use convert::FIX_ALL_KIND;
use position::{PositionEncoding, uri_to_path};
use state::{DocumentCheck, DocumentUpdate, InitializedServer, ReloadOutcome, ServerState};

/// `WATCHED` lists files whose edits trigger a workspace reload, including root `.vscode/settings.json`.
const WATCHED: [&str; 4] = [CONFIG_FILE, PYPROJECT_FILE, baseline::DEFAULT_FILE, VSCODE_SETTINGS];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoopControl {
    Continue,
    Exit,
}

/// Runs the Tersely LSP server over standard input and output until exit.
pub fn run_stdio(config_args: &ConfigArgs, current_dir: &Path) -> Result<(), Error> {
    let (connection, io_threads) = Connection::stdio();
    let res = run_connection(&connection, config_args.clone(), current_dir);
    // `io_threads.join()` waits for the writer thread of lsp-server 0.10.0.
    // That thread ends only after the `Sender` of `connection` drops.
    drop(connection);
    io_threads.join().map_err(|err| Error::lsp(err.to_string()))?;
    res.map_err(|err| Error::lsp(err.to_string()))
}

#[expect(deprecated, reason = "fallback for older LSP clients that only send rootUri")]
fn workspace_root(init_params: &InitializeParams, current_dir: &Path) -> PathBuf {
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
    resolve_path(&project_root(current_dir))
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

#[expect(clippy::as_conversions, reason = "lsp_server provides no conversion from ErrorCode to its i32 value")]
fn error_code(code: ErrorCode) -> i32 {
    code as i32
}

#[expect(
    clippy::let_underscore_must_use,
    reason = "a send fails only after the connection closed, and then no client reads the message"
)]
fn send_message(connection: &Connection, message: Message) {
    let _ = connection.sender.send(message);
}

fn send_log(connection: &Connection, message_type: MessageType, message: String) {
    let notification =
        Notification::new(LogMessage::METHOD.to_string(), LogMessageParams { typ: message_type, message });
    send_message(connection, notification.into());
}

fn publish_diagnostics(connection: &Connection, uri: Uri, diagnostics: Vec<Diagnostic>, version: Option<i32>) {
    let params = PublishDiagnosticsParams::new(uri, diagnostics, version);
    let notification = Notification::new(PublishDiagnostics::METHOD.to_string(), params);
    send_message(connection, notification.into());
}

/// Logs the warnings of `check`, then publishes its `Diagnostic` values with the version of the checked document.
fn publish_document_check(connection: &Connection, uri: Uri, check: DocumentCheck) {
    for warning in check.warnings {
        send_log(connection, MessageType::WARNING, warning);
    }
    publish_diagnostics(connection, uri, check.diagnostics, Some(check.version));
}

/// Logs the warnings of a reload, then publishes the `Diagnostic` values of each open document.
fn publish_reload(connection: &Connection, reload: ReloadOutcome) {
    for warning in reload.warnings {
        send_log(connection, MessageType::WARNING, warning);
    }
    for DocumentUpdate { uri, check } in reload.updates {
        publish_diagnostics(connection, uri, check.diagnostics, Some(check.version));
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

/// Reads the parameters of `request`.
/// When they do not fit the method, this function logs a warning that names `what`.
fn request_params<R: lsp_types::request::Request>(
    connection: &Connection,
    request: Request,
    what: &str,
) -> Option<(RequestId, R::Params)> {
    match request.extract::<R::Params>(R::METHOD) {
        Ok(extracted) => Some(extracted),
        Err(lsp_server::ExtractError::JsonError { error, .. }) => {
            send_log(connection, MessageType::WARNING, format!("invalid {what} params: {error}"));
            None
        }
        Err(lsp_server::ExtractError::MethodMismatch(_)) => None,
    }
}

fn handle_request(connection: &Connection, state: &mut ServerState, request: Request) {
    match request.method.as_str() {
        CodeActionRequest::METHOD => {
            if let Some((id, params)) = request_params::<CodeActionRequest>(connection, request, "codeAction") {
                let response = match state.code_actions(&params) {
                    Ok(actions) => Response::new_ok(id, actions),
                    Err(err) => Response::new_err(id, error_code(ErrorCode::InternalError), err.to_string()),
                };
                send_message(connection, response.into());
            }
        }
        HoverRequest::METHOD => {
            if let Some((id, params)) = request_params::<HoverRequest>(connection, request, "hover") {
                send_message(connection, Response::new_ok(id, state.hover(&params)).into());
            }
        }
        other => {
            let message = format!("unsupported request method: {other}");
            send_message(
                connection,
                Response::new_err(request.id, error_code(ErrorCode::MethodNotFound), message).into(),
            );
        }
    }
}

/// Reads the parameters of `notification`.
/// When they do not fit the method, this function logs a warning.
fn notification_params<N: lsp_types::notification::Notification>(
    connection: &Connection,
    notification: Notification,
) -> Option<N::Params> {
    match notification.extract::<N::Params>(N::METHOD) {
        Ok(params) => Some(params),
        Err(err) => {
            send_log(connection, MessageType::WARNING, format!("invalid {} params: {err}", N::METHOD));
            None
        }
    }
}

fn handle_notification(connection: &Connection, state: &mut ServerState, notification: Notification) -> LoopControl {
    match notification.method.as_str() {
        Exit::METHOD => return LoopControl::Exit,
        DidOpenTextDocument::METHOD => {
            if let Some(params) = notification_params::<DidOpenTextDocument>(connection, notification) {
                let document = params.text_document;
                let check = state.check_and_store(document.uri.clone(), document.text, document.version);
                publish_document_check(connection, document.uri, check);
            }
        }
        DidChangeTextDocument::METHOD => {
            if let Some(params) = notification_params::<DidChangeTextDocument>(connection, notification)
                && let Some(change) = params.content_changes.into_iter().last()
            {
                let uri = params.text_document.uri;
                let version = params.text_document.version;
                let check = state.check_and_store(uri.clone(), change.text, version);
                publish_document_check(connection, uri, check);
            }
        }
        DidSaveTextDocument::METHOD => {
            if let Some(params) = notification_params::<DidSaveTextDocument>(connection, notification) {
                let uri = params.text_document.uri;
                if state.is_config_or_baseline(&uri) {
                    publish_reload(connection, state.reload_workspace());
                } else if let Some(text) = params.text {
                    let version = state.document_version(&uri).unwrap_or(0);
                    let check = state.check_and_store(uri.clone(), text, version);
                    publish_document_check(connection, uri, check);
                } else if let Some(check) = state.recheck_open(&uri) {
                    publish_document_check(connection, uri, check);
                }
            }
        }
        DidCloseTextDocument::METHOD => {
            if let Some(params) = notification_params::<DidCloseTextDocument>(connection, notification) {
                let uri = params.text_document.uri;
                state.close_document(&uri);
                publish_diagnostics(connection, uri, Vec::new(), None);
            }
        }
        DidChangeWatchedFiles::METHOD => {
            if let Some(params) = notification_params::<DidChangeWatchedFiles>(connection, notification)
                && params.changes.iter().any(|event| state.is_config_or_baseline(&event.uri))
            {
                publish_reload(connection, state.reload_workspace());
            }
        }
        _ => {}
    }
    LoopControl::Continue
}

fn run_connection(
    connection: &Connection,
    config_args: ConfigArgs,
    current_dir: &Path,
) -> Result<(), Box<dyn StdError>> {
    let (init_id, raw_params) = connection.initialize_start()?;
    let init_params: InitializeParams = match serde_json::from_value(raw_params) {
        Ok(params) => params,
        Err(err) => {
            let response = Response::new_err(
                init_id,
                error_code(ErrorCode::InvalidParams),
                format!("invalid initialize params: {err}"),
            );
            send_message(connection, response.into());
            return Err(Box::new(err));
        }
    };

    let client_encodings =
        init_params.capabilities.general.as_ref().and_then(|general| general.position_encodings.as_deref());
    let encoding = PositionEncoding::negotiate(client_encodings);
    let root = workspace_root(&init_params, current_dir);

    let init_result = serde_json::json!({
        "capabilities": server_capabilities(encoding),
        "serverInfo": ServerInfo {
            name: "tersely".to_string(),
            version: Some(env!("CARGO_PKG_VERSION").to_string()),
        },
    });
    connection.initialize_finish(init_id, init_result)?;

    let InitializedServer { mut state, warnings: startup_warnings } =
        ServerState::initialize(root, config_args, encoding);
    for warning in startup_warnings {
        send_log(connection, MessageType::WARNING, warning);
    }

    let supports_watched_files_registration = init_params
        .capabilities
        .workspace
        .as_ref()
        .and_then(|workspace| workspace.did_change_watched_files.as_ref())
        .and_then(|capability| capability.dynamic_registration)
        == Some(true);
    if supports_watched_files_registration {
        register_watched_files(connection);
    }

    for message in &connection.receiver {
        match message {
            Message::Request(request) => {
                if connection.handle_shutdown(&request)? {
                    break;
                }
                handle_request(connection, &mut state, request);
            }
            Message::Notification(notification) => {
                if handle_notification(connection, &mut state, notification) == LoopControl::Exit {
                    break;
                }
            }
            Message::Response(_) => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
