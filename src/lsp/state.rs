// SPDX-License-Identifier: MIT
//! The state of the LSP server manages the open buffers and the configuration cache.
//! It also manages the suppression tables and the Vale pool.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use lsp_types::{CodeActionOrCommand, CodeActionParams, Diagnostic, Hover, HoverParams, Uri};

use crate::baseline;
use crate::config::{CONFIG_FILE, Config, ConfigArgs, PYPROJECT_FILE, Resolver};
use crate::diagnostic::Finding;
use crate::discovery::key_of;
use crate::engine::check_text;
use crate::error::Result;
use crate::paths::resolve_path;
use crate::vale::ValePool;

use super::convert::{CodeActionTarget, code_actions_for_range, finding_to_diagnostic, hover_for_position};
use super::position::{LineIndex, PositionEncoding, uri_to_path};

/// `Checked` holds the `Diagnostic` values of one check of an open document, and the warning if the check failed.
pub(super) struct Checked {
    pub(super) version: i32,
    pub(super) diagnostics: Vec<Diagnostic>,
    pub(super) warning: Option<String>,
}

/// `ReloadOutcome` holds what reloading the workspace settings produces: the recomputed `Diagnostic` values of the open
/// documents, and the warnings.
pub(super) struct ReloadOutcome {
    pub(super) updates: Vec<(Uri, Checked)>,
    pub(super) warnings: Vec<String>,
}

/// `OpenDocument` holds one version of an open document with the results that depend on it alone.
struct OpenDocument {
    text: String,
    version: i32,
    index: LineIndex,
    findings: Vec<Finding>,
    /// The first request that needs the text after the safe fixes fills this field.
    fixed: Option<String>,
}

/// `ServerState` holds workspace configuration, open documents, baseline suppressions, and cached Vale sessions.
pub(super) struct ServerState {
    root: PathBuf,
    options: ConfigArgs,
    encoding: PositionEncoding,
    resolver: Resolver,
    baseline_table: baseline::Table,
    vale: ValePool,
    documents: HashMap<Uri, OpenDocument>,
}

fn build_resolver(root: &Path, options: &ConfigArgs) -> (Resolver, Option<String>) {
    match options.resolver(root) {
        Ok(resolver) => (resolver, None),
        Err(err) => (Resolver::new(root.to_path_buf(), Some(Config::default())), Some(err.to_string())),
    }
}

fn load_baseline(root: &Path) -> (baseline::Table, Option<String>) {
    match baseline::load(&root.join(baseline::DEFAULT_FILE)) {
        Ok(table) => (table, None),
        Err(err) => (baseline::Table::new(), Some(err.to_string())),
    }
}

impl ServerState {
    /// Creates LSP workspace state rooted at `root` with startup warnings.
    pub(super) fn new(root: PathBuf, options: ConfigArgs, encoding: PositionEncoding) -> (Self, Vec<String>) {
        let (resolver, cfg_warn) = build_resolver(&root, &options);
        let (baseline_table, base_warn) = load_baseline(&root);
        let warnings = [cfg_warn, base_warn].into_iter().flatten().collect();
        let state = Self {
            root,
            options,
            encoding,
            resolver,
            baseline_table,
            vale: ValePool::new(),
            documents: HashMap::new(),
        };
        (state, warnings)
    }

    /// Runs checks on an open buffer, stores its snapshot, and returns LSP `Diagnostic` values.
    pub(super) fn check_and_store(&mut self, uri: Uri, text: String, version: i32) -> Checked {
        let (findings, warning) = match self.check(&uri, &text) {
            Ok(findings) => (findings, None),
            Err(err) => (Vec::new(), Some(err.to_string())),
        };
        let index = LineIndex::new(&text);
        let diagnostics = findings.iter().map(|f| finding_to_diagnostic(&text, &index, f, self.encoding)).collect();
        self.documents.insert(uri, OpenDocument { text, version, index, findings, fixed: None });
        Checked { version, diagnostics, warning }
    }

    fn check(&mut self, uri: &Uri, text: &str) -> Result<Vec<Finding>> {
        let Some(key) = document_key(&self.root, uri) else {
            return Ok(Vec::new());
        };
        let settings = self.resolver.for_path(&key)?;
        let mut findings = check_text(&key, text, &settings, &mut self.vale)?;
        baseline::apply_file(&mut findings, self.baseline_table.get(&key));
        let floor = settings.min_severity;
        findings.retain(|f| f.severity >= floor);
        Ok(findings)
    }

    pub(super) fn recheck_open(&mut self, uri: &Uri) -> Option<Checked> {
        let doc = self.documents.remove(uri)?;
        Some(self.check_and_store(uri.clone(), doc.text, doc.version))
    }

    /// Returns the stored client version of an open document identified by `uri`.
    pub(super) fn document_version(&self, uri: &Uri) -> Option<i32> {
        self.documents.get(uri).map(|doc| doc.version)
    }

    pub(super) fn close_document(&mut self, uri: &Uri) {
        self.documents.remove(uri);
    }

    /// Reports whether `uri` refers to a Tersely configuration or suppression file.
    pub(super) fn is_config_or_baseline(&self, uri: &Uri) -> bool {
        let Some(path) = uri_to_path(uri) else {
            return false;
        };
        if let Some(ref custom) = self.options.config
            && resolve_path(&path) == resolve_path(custom)
        {
            return true;
        }
        matches!(path.file_name().and_then(|s| s.to_str()), Some(CONFIG_FILE | PYPROJECT_FILE | baseline::DEFAULT_FILE))
    }

    /// Clears cached configuration, baseline, and Vale sessions, then re-checks all open files.
    pub(super) fn reload_workspace(&mut self) -> ReloadOutcome {
        let (resolver, cfg_warn) = build_resolver(&self.root, &self.options);
        self.resolver = resolver;
        self.vale.clear();
        let (table, base_warn) = load_baseline(&self.root);
        self.baseline_table = table;

        let mut warnings: Vec<String> = [cfg_warn, base_warn].into_iter().flatten().collect();

        let mut open: Vec<(Uri, OpenDocument)> = self.documents.drain().collect();
        // The updates and the warnings of a reload keep one order, whatever the order of the `HashMap`.
        open.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));

        let mut updates = Vec::with_capacity(open.len());
        for (uri, doc) in open {
            let mut checked = self.check_and_store(uri.clone(), doc.text, doc.version);
            warnings.extend(checked.warning.take());
            updates.push((uri, checked));
        }
        ReloadOutcome { updates, warnings }
    }

    /// Returns LSP code actions for the stored snapshot referenced by `params`.
    pub(super) fn code_actions(&mut self, params: &CodeActionParams) -> Result<Vec<CodeActionOrCommand>> {
        let uri = &params.text_document.uri;
        let Some(doc) = self.documents.get_mut(uri) else {
            return Ok(Vec::new());
        };
        let Some(key) = document_key(&self.root, uri) else {
            return Ok(Vec::new());
        };
        let settings = self.resolver.for_path(&key)?;
        let target = CodeActionTarget {
            uri,
            key: &key,
            text: &doc.text,
            index: &doc.index,
            findings: &doc.findings,
            settings: &settings,
        };
        code_actions_for_range(&target, &mut doc.fixed, params, self.encoding, &mut self.vale)
    }

    /// Returns rule documentation hover info for the stored snapshot referenced by `params`.
    pub(super) fn hover(&mut self, params: &HoverParams) -> Option<Hover> {
        let pos = &params.text_document_position_params;
        let uri = &pos.text_document.uri;
        let doc = self.documents.get(uri)?;
        let key = document_key(&self.root, uri)?;
        let settings = self.resolver.for_path(&key).ok()?;
        hover_for_position(&doc.text, &doc.index, &doc.findings, &settings, pos.position, self.encoding)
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
    fn the_fix_all_text_is_kept_until_the_document_changes() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = resolve_path(dir.path());
        let url = url::Url::from_file_path(root.join("notes.md")).map_err(|()| "non-absolute path")?;
        let uri: Uri = url.as_str().parse()?;
        let (mut state, _) = ServerState::new(root, ConfigArgs::default(), PositionEncoding::negotiate(None));
        state.check_and_store(uri.clone(), "- Run audit. Check output.\n".to_string(), 1);
        let params = CodeActionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range: Range::new(Position::new(0, 0), Position::new(0, 26)),
            context: CodeActionContext::default(),
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        };
        assert!(state.documents[&uri].fixed.is_none());
        let first = state.code_actions(&params)?.len();
        assert!(state.documents[&uri].fixed.is_some());
        assert_eq!(state.code_actions(&params)?.len(), first);
        state.check_and_store(uri.clone(), "- Run audit.\n".to_string(), 2);
        assert!(state.documents[&uri].fixed.is_none());
        Ok(())
    }
}
