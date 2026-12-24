// SPDX-License-Identifier: MIT

use std::fs;
use std::io;
use std::path::Path;
use std::thread::JoinHandle;
use std::time::Duration;

use lsp_types::notification::Initialized;
use lsp_types::request::{Initialize, Shutdown};
use lsp_types::{
    ClientCapabilities, CodeAction, CodeActionContext, CodeActionOrCommand, CodeActionParams, DiagnosticSeverity,
    DidChangeTextDocumentParams, DidChangeWatchedFilesClientCapabilities, DidChangeWatchedFilesParams,
    DidCloseTextDocumentParams, DidOpenTextDocumentParams, FileChangeType, FileEvent, Hover, HoverContents,
    HoverParams, InitializedParams, MarkupKind, NumberOrString, PartialResultParams, Position, PositionEncodingKind,
    Range, TextDocumentContentChangeEvent, TextDocumentIdentifier, TextDocumentItem, TextDocumentPositionParams,
    TextEdit, VersionedTextDocumentIdentifier, WorkDoneProgressParams, WorkspaceClientCapabilities, WorkspaceFolder,
};

use super::*;

fn file_uri(path: &Path) -> Result<Uri, Box<dyn StdError>> {
    let url = url::Url::from_file_path(path).map_err(|()| format!("non-absolute path: {}", path.display()))?;
    Ok(url.as_str().parse::<Uri>()?)
}

fn recv_timeout(connection: &Connection) -> Result<Message, Box<dyn StdError>> {
    Ok(connection.receiver.recv_timeout(Duration::from_secs(10))?)
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned lsp-server, so a new variant arrives only with a deliberate update"
)]
fn recv_diagnostics(
    connection: &Connection,
    expected_uri: &Uri,
) -> Result<PublishDiagnosticsParams, Box<dyn StdError>> {
    loop {
        match recv_timeout(connection)? {
            Message::Notification(notification) if notification.method == PublishDiagnostics::METHOD => {
                let params = notification.extract::<PublishDiagnosticsParams>(PublishDiagnostics::METHOD)?;
                if &params.uri == expected_uri {
                    return Ok(params);
                }
            }
            Message::Notification(_) => {}
            other => return Err(format!("expected publishDiagnostics notification, got {other:?}").into()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WatchRegistration {
    None,
    Expected,
}

struct TestServer {
    client: Connection,
    handle: JoinHandle<io::Result<()>>,
    capabilities: ServerCapabilities,
}

fn start_test_server(
    root_uri: Uri,
    capabilities: ClientCapabilities,
    watch_registration: WatchRegistration,
) -> Result<TestServer, Box<dyn StdError>> {
    let (client_connection, server_connection) = Connection::memory();
    // The initialize request names the workspace folder, so the server never uses this current directory.
    let server_handle = std::thread::spawn(move || {
        run_connection(&server_connection, ConfigArgs::default(), Path::new("/"))
            .map_err(|err| io::Error::other(err.to_string()))
    });

    let init_params = InitializeParams {
        workspace_folders: Some(vec![WorkspaceFolder { uri: root_uri, name: "workspace".to_string() }]),
        capabilities,
        ..InitializeParams::default()
    };
    send_message(
        &client_connection,
        Request::new(RequestId::from(1), Initialize::METHOD.to_string(), init_params).into(),
    );
    let Message::Response(init_response) = recv_timeout(&client_connection)? else {
        return Err("expected initialize response".into());
    };
    assert_eq!(init_response.id, RequestId::from(1));
    let init_value = init_response.response_result.map_err(|err| err.message)?;
    let server_capabilities: ServerCapabilities = serde_json::from_value(init_value["capabilities"].clone())?;

    send_message(&client_connection, Notification::new(Initialized::METHOD.to_string(), InitializedParams {}).into());
    if watch_registration == WatchRegistration::Expected {
        let Message::Request(register_request) = recv_timeout(&client_connection)? else {
            return Err("expected registerCapability request".into());
        };
        assert_eq!(register_request.method, RegisterCapability::METHOD);
        send_message(&client_connection, Response::new_ok(register_request.id, ()).into());
    }
    Ok(TestServer { client: client_connection, handle: server_handle, capabilities: server_capabilities })
}

fn open_document(connection: &Connection, uri: &Uri, language_id: &str, version: i32, text: &str) {
    send_message(
        connection,
        Notification::new(
            DidOpenTextDocument::METHOD.to_string(),
            DidOpenTextDocumentParams {
                text_document: TextDocumentItem::new(uri.clone(), language_id.to_string(), version, text.to_string()),
            },
        )
        .into(),
    );
}

fn shutdown_test_server(
    client_connection: &Connection,
    server_handle: JoinHandle<io::Result<()>>,
) -> Result<(), Box<dyn StdError>> {
    send_message(client_connection, Request::new(RequestId::from(99), Shutdown::METHOD.to_string(), ()).into());
    let Message::Response(shutdown_response) = recv_timeout(client_connection)? else {
        return Err("expected shutdown response".into());
    };
    assert_eq!(shutdown_response.id, RequestId::from(99));
    send_message(client_connection, Notification::new(Exit::METHOD.to_string(), ()).into());
    let joined = server_handle.join().map_err(|_| "server thread panicked")?;
    joined?;
    Ok(())
}

#[test]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned lsp-server, so a new variant arrives only with a deliberate update"
)]
fn a_notification_with_malformed_params_is_logged() -> Result<(), Box<dyn StdError>> {
    let dir = tempfile::tempdir()?;
    let root = resolve_path(dir.path());
    let server = start_test_server(file_uri(&root)?, ClientCapabilities::default(), WatchRegistration::None)?;
    send_message(
        &server.client,
        Notification { method: DidOpenTextDocument::METHOD.to_string(), params: serde_json::json!({}) }.into(),
    );
    loop {
        match recv_timeout(&server.client)? {
            Message::Notification(notification) if notification.method == LogMessage::METHOD => {
                let params = notification.extract::<LogMessageParams>(LogMessage::METHOD)?;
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
    let dir = tempfile::tempdir()?;
    let root = resolve_path(dir.path());
    fs::write(root.join(".tersely.toml"), "[doc-formats]\npython = \"none\"\n")?;
    let py_uri = file_uri(&root.join("sample.py"))?;

    let server = start_test_server(file_uri(&root)?, ClientCapabilities::default(), WatchRegistration::None)?;
    assert_eq!(server.capabilities.position_encoding, Some(PositionEncodingKind::UTF16));
    assert_eq!(server.capabilities.hover_provider, Some(HoverProviderCapability::Simple(true)));

    open_document(&server.client, &py_uri, "python", 1, "# 한글 should work. Second.\n");
    let py_diagnostics = recv_diagnostics(&server.client, &py_uri)?;
    assert_eq!(py_diagnostics.version, Some(1));
    let modal_diagnostic = py_diagnostics
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == Some(NumberOrString::String("modals".to_string())))
        .ok_or("missing modals diagnostic")?;
    assert_eq!(modal_diagnostic.source.as_deref(), Some("tersely"));
    assert_eq!(modal_diagnostic.severity, Some(DiagnosticSeverity::ERROR));
    assert_eq!(modal_diagnostic.range, Range::new(Position::new(0, 5), Position::new(0, 25)));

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
    let Message::Response(hover_response) = recv_timeout(&server.client)? else {
        return Err("expected hover response".into());
    };
    let hover: Option<Hover> = serde_json::from_value(hover_response.response_result.map_err(|err| err.message)?)?;
    let hover = hover.ok_or("expected non-empty hover")?;
    let HoverContents::Markup(content) = hover.contents else {
        return Err("expected markup hover contents".into());
    };
    assert_eq!(content.kind, MarkupKind::Markdown);
    assert!(content.value.contains("# `modals`\n"));
    assert!(content.value.contains("\n## Resolve a finding\n"));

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
    let diagnostics_after_change = recv_diagnostics(&server.client, &py_uri)?;
    assert_eq!(diagnostics_after_change.version, Some(2));
    assert_eq!(diagnostics_after_change.diagnostics, Vec::new());

    shutdown_test_server(&server.client, server.handle)
}

#[test]
fn lsp_e2e_code_actions_watched_config_reload_and_close() -> Result<(), Box<dyn StdError>> {
    let dir = tempfile::tempdir()?;
    let root = resolve_path(dir.path());
    let config_path = root.join(".tersely.toml");
    let py_uri = file_uri(&root.join("sample.py"))?;
    let config_uri = file_uri(&config_path)?;

    let client_capabilities = ClientCapabilities {
        workspace: Some(WorkspaceClientCapabilities {
            did_change_watched_files: Some(DidChangeWatchedFilesClientCapabilities {
                dynamic_registration: Some(true),
                relative_pattern_support: None,
            }),
            ..WorkspaceClientCapabilities::default()
        }),
        ..ClientCapabilities::default()
    };
    let server = start_test_server(file_uri(&root)?, client_capabilities, WatchRegistration::Expected)?;

    open_document(&server.client, &py_uri, "python", 1, "#Run audit.\n");
    let initial_diagnostics = recv_diagnostics(&server.client, &py_uri)?;
    assert!(
        !initial_diagnostics
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == Some(NumberOrString::String("terms".to_string())))
    );

    fs::write(&config_path, "[terms]\ncheck = [\"audit\"]\n[doc-formats]\npython = \"none\"\n")?;
    send_message(
        &server.client,
        Notification::new(
            DidChangeWatchedFiles::METHOD.to_string(),
            DidChangeWatchedFilesParams { changes: vec![FileEvent::new(config_uri, FileChangeType::CHANGED)] },
        )
        .into(),
    );
    let diagnostics_after_reload = recv_diagnostics(&server.client, &py_uri)?;
    assert!(
        diagnostics_after_reload
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == Some(NumberOrString::String("terms".to_string())))
    );

    send_message(
        &server.client,
        Request::new(
            RequestId::from(3),
            CodeActionRequest::METHOD.to_string(),
            CodeActionParams {
                text_document: TextDocumentIdentifier::new(py_uri.clone()),
                range: Range::new(Position::new(0, 0), Position::new(0, 11)),
                context: CodeActionContext::default(),
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            },
        )
        .into(),
    );
    let Message::Response(code_action_response) = recv_timeout(&server.client)? else {
        return Err("expected codeAction response".into());
    };
    let actions: Vec<CodeActionOrCommand> =
        serde_json::from_value(code_action_response.response_result.map_err(|err| err.message)?)?;
    assert!(actions.iter().any(|item| matches!(
        item,
        CodeActionOrCommand::CodeAction(action)
            if action.title == "Insert space after comment marker (Tersely marker-space)"
                && action.is_preferred == Some(true)
    )));
    assert!(actions.iter().any(|item| matches!(
        item,
        CodeActionOrCommand::CodeAction(action)
            if action.title == "Replace with 'check' (Tersely terms)" && action.is_preferred == Some(false)
    )));
    assert!(actions.iter().any(|item| matches!(
        item,
        CodeActionOrCommand::CodeAction(action)
            if action.kind.as_ref().map(CodeActionKind::as_str) == Some(FIX_ALL_KIND)
    )));

    send_message(
        &server.client,
        Notification::new(
            DidCloseTextDocument::METHOD.to_string(),
            DidCloseTextDocumentParams { text_document: TextDocumentIdentifier::new(py_uri.clone()) },
        )
        .into(),
    );
    let diagnostics_after_close = recv_diagnostics(&server.client, &py_uri)?;
    assert_eq!(diagnostics_after_close.diagnostics, Vec::new());

    shutdown_test_server(&server.client, server.handle)
}

#[test]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned lsp-server, so a new variant arrives only with a deliberate update"
)]
fn lsp_reloads_root_vscode_settings_and_logs_broken_jsonc_once() -> Result<(), Box<dyn StdError>> {
    let dir = tempfile::tempdir()?;
    let root = resolve_path(dir.path());
    let vscode_dir = root.join(".vscode");
    fs::create_dir_all(&vscode_dir)?;
    let vscode_config = vscode_dir.join("settings.json");
    let vscode_uri = file_uri(&vscode_config)?;
    fs::write(root.join(".tersely.toml"), "[doc-formats]\nc = \"none\"\ncpp = \"none\"\n")?;
    let header_uri = file_uri(&root.join("a.h"))?;

    let server = start_test_server(file_uri(&root)?, ClientCapabilities::default(), WatchRegistration::None)?;
    // Without `.vscode/settings.json` associations, Vim treats `a.h` as C, where `/* ... */` is valid.
    open_document(&server.client, &header_uri, "c", 1, "/* C comment. */\nint x;\n");
    let initial_diagnostics = recv_diagnostics(&server.client, &header_uri)?;
    assert_eq!(initial_diagnostics.diagnostics, Vec::new());

    fs::write(&vscode_config, "{\n  \"files.associations\": { \"*.h\": \"cpp\" }\n}\n")?;
    send_message(
        &server.client,
        Notification::new(
            DidChangeWatchedFiles::METHOD.to_string(),
            DidChangeWatchedFilesParams { changes: vec![FileEvent::new(vscode_uri.clone(), FileChangeType::CREATED)] },
        )
        .into(),
    );
    let diagnostics_after_reload = recv_diagnostics(&server.client, &header_uri)?;
    assert!(
        diagnostics_after_reload
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == Some(NumberOrString::String("cpp-line-comment".to_string()))),
        "{:?}",
        diagnostics_after_reload.diagnostics
    );

    // If `.vscode/settings.json` is broken, the server logs one warning and uses Vim detection instead.
    fs::write(&vscode_config, "{ broken")?;
    send_message(
        &server.client,
        Notification::new(
            DidChangeWatchedFiles::METHOD.to_string(),
            DidChangeWatchedFilesParams { changes: vec![FileEvent::new(vscode_uri, FileChangeType::CHANGED)] },
        )
        .into(),
    );
    let mut warning_count = 0usize;
    let mut has_received_diagnostics = false;
    while !has_received_diagnostics || warning_count == 0 {
        match recv_timeout(&server.client)? {
            Message::Notification(notification) if notification.method == LogMessage::METHOD => {
                let params = notification.extract::<LogMessageParams>(LogMessage::METHOD)?;
                if params.typ == MessageType::WARNING {
                    warning_count += 1;
                }
            }
            Message::Notification(notification) if notification.method == PublishDiagnostics::METHOD => {
                let params = notification.extract::<PublishDiagnosticsParams>(PublishDiagnostics::METHOD)?;
                if params.uri == header_uri {
                    assert_eq!(params.diagnostics, Vec::new());
                    has_received_diagnostics = true;
                }
            }
            _ => {}
        }
    }
    assert_eq!(warning_count, 1);

    shutdown_test_server(&server.client, server.handle)
}

#[test]
fn lsp_e2e_quickfixes_cover_marker_space_annotation_and_empty_comment() -> Result<(), Box<dyn StdError>> {
    let dir = tempfile::tempdir()?;
    let root = resolve_path(dir.path());
    fs::write(root.join(".tersely.toml"), "[doc-formats]\npython = \"none\"\n")?;
    let py_uri = file_uri(&root.join("sample.py"))?;

    let server = start_test_server(file_uri(&root)?, ClientCapabilities::default(), WatchRegistration::None)?;
    let source = concat!(
        "#Missing space.\n",
        "# TODO:Missing blank.\n",
        "# todo: Lowercase keyword.\n",
        "x = 1\n",
        "#\n",
        "y = 2\n",
    );
    open_document(&server.client, &py_uri, "python", 1, source);
    let _diagnostics = recv_diagnostics(&server.client, &py_uri)?;

    send_message(
        &server.client,
        Request::new(
            RequestId::from(4),
            CodeActionRequest::METHOD.to_string(),
            CodeActionParams {
                text_document: TextDocumentIdentifier::new(py_uri.clone()),
                range: Range::new(Position::new(0, 0), Position::new(5, 0)),
                context: CodeActionContext {
                    only: Some(vec![CodeActionKind::QUICKFIX]),
                    ..CodeActionContext::default()
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            },
        )
        .into(),
    );
    let Message::Response(response) = recv_timeout(&server.client)? else {
        return Err("expected codeAction response".into());
    };
    let actions: Vec<CodeActionOrCommand> =
        serde_json::from_value(response.response_result.map_err(|err| err.message)?)?;
    let quick_fixes: Vec<&CodeAction> = actions
        .iter()
        .filter_map(|item| match item {
            CodeActionOrCommand::CodeAction(action) => Some(action),
            CodeActionOrCommand::Command(_) => None,
        })
        .collect();

    let find_action = |title: &str| -> Result<&CodeAction, Box<dyn StdError>> {
        quick_fixes
            .iter()
            .copied()
            .find(|action| action.title == title)
            .ok_or_else(|| format!("missing action '{title}' in {quick_fixes:?}").into())
    };
    let single_edit_of = |action: &CodeAction| -> Result<TextEdit, Box<dyn StdError>> {
        let edits = action
            .edit
            .as_ref()
            .and_then(|edit| edit.changes.as_ref())
            .and_then(|changes| changes.get(&py_uri))
            .ok_or_else(|| format!("missing text edits in {action:?}"))?;
        assert_eq!(edits.len(), 1, "expected one text edit in {action:?}");
        assert_eq!(action.diagnostics.as_ref().map(Vec::len), Some(1), "expected linked diagnostic in {action:?}");
        Ok(edits[0].clone())
    };

    let marker = find_action("Insert space after comment marker (Tersely marker-space)")?;
    assert_eq!(marker.is_preferred, Some(true));
    assert_eq!(
        single_edit_of(marker)?,
        TextEdit::new(Range::new(Position::new(0, 0), Position::new(0, 1)), "# ".to_string())
    );

    let blank = find_action("Replace with 'TODO: ' (Tersely comment-annotation)")?;
    assert_eq!(blank.is_preferred, Some(true));
    assert_eq!(
        single_edit_of(blank)?,
        TextEdit::new(Range::new(Position::new(1, 2), Position::new(1, 7)), "TODO: ".to_string())
    );

    let case = find_action("Replace with 'TODO' (Tersely comment-annotation)")?;
    assert_eq!(case.is_preferred, Some(false));
    assert_eq!(
        single_edit_of(case)?,
        TextEdit::new(Range::new(Position::new(2, 2), Position::new(2, 6)), "TODO".to_string())
    );

    let empty = find_action("Delete empty comment (Tersely empty-comment)")?;
    assert_eq!(empty.is_preferred, Some(false));
    assert_eq!(
        single_edit_of(empty)?,
        TextEdit::new(Range::new(Position::new(4, 0), Position::new(5, 0)), String::new())
    );

    shutdown_test_server(&server.client, server.handle)
}
