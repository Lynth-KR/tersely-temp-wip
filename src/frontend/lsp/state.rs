// SPDX-License-Identifier: MIT
//! The state of the LSP server manages the open buffers and the configuration cache.
//! It also manages the suppressions file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use lsp_types::{CodeActionOrCommand, CodeActionParams, Diagnostic, Hover, HoverParams, Uri};

use crate::check::discovery::key_of;
use crate::check::engine::check_text;
use crate::infra::paths::resolve_path;
use crate::outcome::diagnostic::Finding;
use crate::outcome::error::Result;
use crate::project::{Head, Project, VSCODE_SETTINGS};
use crate::settings::baseline;
use crate::settings::config::{CONFIG_FILE, Config, ConfigArgs, PYPROJECT_FILE};

use super::convert::{CodeActionTarget, code_actions_for_range, finding_to_diagnostic, hover_for_position};
use super::position::{LineIndex, PositionEncoding, uri_to_path};

pub(super) struct DocumentCheck {
    pub(super) version: i32,
    pub(super) diagnostics: Vec<Diagnostic>,
    pub(super) warnings: Vec<String>,
}

/// `DocumentUpdate` pairs an open document URI with its recomputed `Diagnostic` values after a workspace reload.
pub(super) struct DocumentUpdate {
    pub(super) uri: Uri,
    pub(super) check: DocumentCheck,
}

/// `ReloadOutcome` contains what reloading the workspace settings produces: the recomputed `Diagnostic` values of the
/// open documents, and the warnings.
pub(super) struct ReloadOutcome {
    pub(super) updates: Vec<DocumentUpdate>,
    pub(super) warnings: Vec<String>,
}

/// `InitializedServer` pairs the initial `ServerState` with warnings produced while loading the workspace settings and
/// the suppressions file.
pub(super) struct InitializedServer {
    pub(super) state: ServerState,
    pub(super) warnings: Vec<String>,
}

/// `OpenDocument` contains one version of an open document with the results that depend on it alone.
struct OpenDocument {
    text: String,
    version: i32,
    index: LineIndex,
    findings: Vec<Finding>,
    /// The first request that needs the text after the safe fixes fills this field.
    cached_fixed_text: Option<String>,
}

/// `ServerState` contains the workspace configuration, the open documents, and the counts of the suppressions file.
pub(super) struct ServerState {
    root: PathBuf,
    config_args: ConfigArgs,
    encoding: PositionEncoding,
    project: Project,
    baseline_table: baseline::Table,
    documents: HashMap<Uri, OpenDocument>,
}

/// This struct pairs the loaded workspace `Project` with any non-fatal loading warning.
struct ProjectLoad {
    project: Project,
    warning: Option<String>,
}

/// This struct pairs the loaded `baseline::Table` with any non-fatal loading warning.
struct BaselineLoad {
    table: baseline::Table,
    warning: Option<String>,
}

fn build_project(root: &Path, config_args: &ConfigArgs) -> ProjectLoad {
    match config_args.project(root) {
        Ok(project) => ProjectLoad { project, warning: None },
        Err(err) => ProjectLoad {
            project: Project::new(root.to_path_buf(), Some(Config::default())),
            warning: Some(err.to_string()),
        },
    }
}

fn load_baseline(root: &Path) -> BaselineLoad {
    match baseline::load(&root.join(baseline::DEFAULT_FILE)) {
        Ok(table) => BaselineLoad { table, warning: None },
        Err(err) => BaselineLoad { table: baseline::Table::new(), warning: Some(err.to_string()) },
    }
}

impl ServerState {
    pub(super) fn initialize(root: PathBuf, config_args: ConfigArgs, encoding: PositionEncoding) -> InitializedServer {
        let ProjectLoad { project, warning: config_warning } = build_project(&root, &config_args);
        let BaselineLoad { table: baseline_table, warning: baseline_warning } = load_baseline(&root);
        let warnings = [config_warning, baseline_warning].into_iter().flatten().collect();
        let state = Self { root, config_args, encoding, project, baseline_table, documents: HashMap::new() };
        InitializedServer { state, warnings }
    }

    pub(super) fn check_and_store(&mut self, uri: Uri, text: String, version: i32) -> DocumentCheck {
        let (findings, check_error) = match self.check(&uri, &text) {
            Ok(findings) => (findings, None),
            Err(err) => (Vec::new(), Some(err.to_string())),
        };
        // Checking a buffer can lazily load `.vscode/settings.json`, so draining here surfaces parse warnings once.
        let mut warnings = self.project.take_warnings();
        warnings.extend(check_error);
        let index = LineIndex::new(&text);
        let diagnostics =
            findings.iter().map(|finding| finding_to_diagnostic(&text, &index, finding, self.encoding)).collect();
        self.documents.insert(uri, OpenDocument { text, version, index, findings, cached_fixed_text: None });
        DocumentCheck { version, diagnostics, warnings }
    }

    fn check(&mut self, uri: &Uri, text: &str) -> Result<Vec<Finding>> {
        let Some(key) = document_key(&self.root, uri) else {
            return Ok(Vec::new());
        };
        let file = self.project.file(&key, Head::Text(text))?;
        let floor = file.config.min_severity;
        let mut findings = check_text(&file, text)?;
        baseline::apply_file(&mut findings, self.baseline_table.get(&key));
        findings.retain(|finding| finding.severity >= floor);
        Ok(findings)
    }

    pub(super) fn recheck_open(&mut self, uri: &Uri) -> Option<DocumentCheck> {
        let document = self.documents.remove(uri)?;
        Some(self.check_and_store(uri.clone(), document.text, document.version))
    }

    pub(super) fn document_version(&self, uri: &Uri) -> Option<i32> {
        self.documents.get(uri).map(|document| document.version)
    }

    pub(super) fn close_document(&mut self, uri: &Uri) {
        self.documents.remove(uri);
    }

    /// Reports whether `uri` refers to a Tersely configuration file, suppressions file, or `.vscode/settings.json`.
    pub(super) fn is_config_or_baseline(&self, uri: &Uri) -> bool {
        let Some(path) = uri_to_path(uri) else {
            return false;
        };
        if let Some(ref custom_config) = self.config_args.config
            && resolve_path(&path) == resolve_path(custom_config)
        {
            return true;
        }
        // Comparing resolved paths limits `.vscode/settings.json` reloads to the workspace root.
        if resolve_path(&path) == resolve_path(&self.root.join(VSCODE_SETTINGS)) {
            return true;
        }
        matches!(
            path.file_name().and_then(|name| name.to_str()),
            Some(CONFIG_FILE | PYPROJECT_FILE | baseline::DEFAULT_FILE)
        )
    }

    /// Clears the cached configuration and suppressions, then re-checks all open files.
    pub(super) fn reload_workspace(&mut self) -> ReloadOutcome {
        let ProjectLoad { project, warning: config_warning } = build_project(&self.root, &self.config_args);
        self.project = project;
        let BaselineLoad { table, warning: baseline_warning } = load_baseline(&self.root);
        self.baseline_table = table;

        let mut warnings: Vec<String> = [config_warning, baseline_warning].into_iter().flatten().collect();

        let mut open_documents: Vec<(Uri, OpenDocument)> = self.documents.drain().collect();
        // The updates and the warnings of a reload retain one order, whatever the order of the `HashMap`.
        open_documents.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));

        let mut updates = Vec::with_capacity(open_documents.len());
        for (uri, document) in open_documents {
            let mut check = self.check_and_store(uri.clone(), document.text, document.version);
            warnings.extend(std::mem::take(&mut check.warnings));
            updates.push(DocumentUpdate { uri, check });
        }
        ReloadOutcome { updates, warnings }
    }

    /// Returns LSP code actions for the stored snapshot referenced by `params`.
    pub(super) fn code_actions(&mut self, params: &CodeActionParams) -> Result<Vec<CodeActionOrCommand>> {
        let uri = &params.text_document.uri;
        let Some(document) = self.documents.get_mut(uri) else {
            return Ok(Vec::new());
        };
        let Some(key) = document_key(&self.root, uri) else {
            return Ok(Vec::new());
        };
        let file = self.project.file(&key, Head::Text(&document.text))?;
        let target = CodeActionTarget {
            uri,
            file: &file,
            text: &document.text,
            index: &document.index,
            findings: &document.findings,
        };
        code_actions_for_range(&target, &mut document.cached_fixed_text, params, self.encoding)
    }

    /// Returns rule documentation hover info for the stored snapshot referenced by `params`.
    pub(super) fn hover(&mut self, params: &HoverParams) -> Option<Hover> {
        let position_params = &params.text_document_position_params;
        let uri = &position_params.text_document.uri;
        let document = self.documents.get(uri)?;
        hover_for_position(&document.text, &document.index, &document.findings, position_params.position, self.encoding)
    }
}

/// Returns the key of the file that `uri` names under `root`, if it names a file.
fn document_key(root: &Path, uri: &Uri) -> Option<String> {
    uri_to_path(uri).map(|path| key_of(root, &resolve_path(&path)))
}

#[cfg(test)]
mod tests {
    use lsp_types::{
        CodeActionContext, PartialResultParams, Position, Range, TextDocumentIdentifier, WorkDoneProgressParams,
    };

    use super::*;

    #[test]
    fn the_fix_all_text_is_retained_until_the_document_changes() -> std::result::Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let root = resolve_path(dir.path());
        std::fs::write(root.join(".tersely.toml"), "[doc-formats]\npython = \"none\"\n")?;
        let url = url::Url::from_file_path(root.join("sample.py")).map_err(|()| "non-absolute path")?;
        let uri: Uri = url.as_str().parse()?;
        let mut state = ServerState::initialize(root, ConfigArgs::default(), PositionEncoding::negotiate(None)).state;
        state.check_and_store(uri.clone(), "#Run audit.\n".to_string(), 1);
        let params = CodeActionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range: Range::new(Position::new(0, 0), Position::new(0, 11)),
            context: CodeActionContext::default(),
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        };
        assert!(state.documents[&uri].cached_fixed_text.is_none());
        let first_action_count = state.code_actions(&params)?.len();
        assert!(first_action_count > 0);
        assert!(state.documents[&uri].cached_fixed_text.is_some());
        assert_eq!(state.code_actions(&params)?.len(), first_action_count);
        state.check_and_store(uri.clone(), "# Run audit.\n".to_string(), 2);
        assert!(state.documents[&uri].cached_fixed_text.is_none());
        Ok(())
    }
}
