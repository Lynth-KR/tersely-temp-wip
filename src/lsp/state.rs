// SPDX-License-Identifier: MIT
//! Manages open LSP buffers, configuration caching, suppression tables, and Vale pooling.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use lsp_types::{CodeActionOrCommand, CodeActionParams, Diagnostic, Hover, HoverParams, Uri};

use crate::baseline;
use crate::config::{Config, Resolver, load_config_file};
use crate::diagnostic::Finding;
use crate::discovery::key_of;
use crate::engine::check_text;
use crate::error::Result;
use crate::paths::resolve_path;
use crate::vale::ValePool;

use super::convert::{CodeActionTarget, code_actions_for_range, finding_to_diagnostic, hover_for_position};
use super::position::{LineIndex, PositionEncoding, uri_to_path};

/// Startup flags forwarded from `tersely lsp` to workspace configuration loading.
#[derive(Clone, Debug, Default)]
pub(super) struct ServerOptions {
    pub(super) config: Option<PathBuf>,
    pub(super) isolated: bool,
}

/// Recomputed open-document diagnostics and warnings produced by reloading workspace settings.
pub(super) struct ReloadOutcome {
    pub(super) updates: Vec<(Uri, i32, Vec<Diagnostic>)>,
    pub(super) warnings: Vec<String>,
}

struct OpenDocument {
    text: String,
    version: i32,
    findings: Vec<Finding>,
}

/// Holds workspace configuration, open documents, baseline suppressions, and cached Vale sessions.
pub(super) struct ServerState {
    root: PathBuf,
    options: ServerOptions,
    encoding: PositionEncoding,
    resolver: Resolver,
    baseline_table: baseline::Table,
    vale: ValePool,
    documents: HashMap<Uri, OpenDocument>,
}

fn build_resolver(root: &Path, options: &ServerOptions) -> (Resolver, Option<String>) {
    let mut warning = None;
    let fixed = if options.isolated {
        Some(Config::default())
    } else if let Some(ref cfg_path) = options.config {
        match load_config_file(cfg_path, Some(root), 0) {
            Ok(cfg) => Some(cfg),
            Err(err) => {
                warning = Some(err.to_string());
                Some(Config::default())
            }
        }
    } else {
        None
    };
    (Resolver::new(root.to_path_buf(), fixed, Box::new(Ok)), warning)
}

fn load_baseline(root: &Path) -> (baseline::Table, Option<String>) {
    match baseline::load(&root.join(baseline::DEFAULT_FILE)) {
        Ok(table) => (table, None),
        Err(err) => (baseline::Table::new(), Some(err.to_string())),
    }
}

impl ServerState {
    /// Creates LSP workspace state rooted at `root` with startup warnings.
    pub(super) fn new(root: PathBuf, options: ServerOptions, encoding: PositionEncoding) -> (Self, Vec<String>) {
        let (resolver, cfg_warn) = build_resolver(&root, &options);
        let (baseline_table, base_warn) = load_baseline(&root);
        let mut warnings = Vec::new();
        if let Some(msg) = cfg_warn {
            warnings.push(msg);
        }
        if let Some(msg) = base_warn {
            warnings.push(msg);
        }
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

    /// Runs checks on an open buffer, stores its snapshot, and returns LSP diagnostics.
    pub(super) fn check_and_store(
        &mut self,
        uri: Uri,
        text: String,
        version: i32,
    ) -> (Vec<Diagnostic>, Option<String>) {
        let Some(path) = uri_to_path(&uri) else {
            self.documents.insert(uri, OpenDocument { text, version, findings: Vec::new() });
            return (Vec::new(), None);
        };
        let key = key_of(&self.root, &resolve_path(&path));
        let settings = match self.resolver.for_path(&key) {
            Ok(cfg) => cfg,
            Err(err) => {
                self.documents.insert(uri, OpenDocument { text, version, findings: Vec::new() });
                return (Vec::new(), Some(err.to_string()));
            }
        };
        let mut filtered = match check_text(&key, &text, &settings, &mut self.vale) {
            Ok(items) => items,
            Err(err) => {
                self.documents.insert(uri, OpenDocument { text, version, findings: Vec::new() });
                return (Vec::new(), Some(err.to_string()));
            }
        };

        if !self.baseline_table.is_empty() {
            let pairs: Vec<(String, Finding)> = filtered.iter().map(|f| (key.clone(), f.clone())).collect();
            let checked = HashSet::from([key]);
            let (kept, _) = baseline::apply(&pairs, &self.baseline_table, &checked);
            filtered = kept.into_iter().map(|(_, f)| f).collect();
        }
        let floor = settings.min_severity.rank();
        filtered.retain(|f| f.severity.rank() >= floor);

        let index = LineIndex::new(&text);
        let diagnostics: Vec<Diagnostic> =
            filtered.iter().map(|f| finding_to_diagnostic(&text, &index, f, self.encoding)).collect();
        self.documents.insert(uri, OpenDocument { text, version, findings: filtered });
        (diagnostics, None)
    }

    /// Re-runs checks on an already open document identified by `uri`.
    pub(super) fn recheck_open(&mut self, uri: &Uri) -> Option<(i32, Vec<Diagnostic>, Option<String>)> {
        let (text, version) = {
            let doc = self.documents.get(uri)?;
            (doc.text.clone(), doc.version)
        };
        let (diagnostics, warning) = self.check_and_store(uri.clone(), text, version);
        Some((version, diagnostics, warning))
    }

    /// Returns the stored client version of an open document identified by `uri`.
    pub(super) fn document_version(&self, uri: &Uri) -> Option<i32> {
        self.documents.get(uri).map(|doc| doc.version)
    }

    /// Removes `uri` from tracked open buffers.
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
        matches!(
            path.file_name().and_then(|s| s.to_str()),
            Some(".tersely.toml" | "pyproject.toml" | baseline::DEFAULT_FILE)
        )
    }

    /// Clears cached configuration, baseline, and Vale sessions, then re-checks all open files.
    pub(super) fn reload_workspace(&mut self) -> ReloadOutcome {
        let (resolver, cfg_warn) = build_resolver(&self.root, &self.options);
        self.resolver = resolver;
        self.vale.clear();
        let (table, base_warn) = load_baseline(&self.root);
        self.baseline_table = table;

        let mut warnings = Vec::new();
        if let Some(msg) = cfg_warn {
            warnings.push(msg);
        }
        if let Some(msg) = base_warn {
            warnings.push(msg);
        }

        let mut open: Vec<(Uri, String, i32)> =
            self.documents.iter().map(|(uri, doc)| (uri.clone(), doc.text.clone(), doc.version)).collect();
        open.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));

        let mut updates = Vec::with_capacity(open.len());
        for (uri, text, version) in open {
            let (diags, check_warn) = self.check_and_store(uri.clone(), text, version);
            if let Some(msg) = check_warn {
                warnings.push(msg);
            }
            updates.push((uri, version, diags));
        }
        ReloadOutcome { updates, warnings }
    }

    /// Returns LSP code actions for the stored snapshot referenced by `params`.
    pub(super) fn code_actions(&mut self, params: &CodeActionParams) -> Result<Vec<CodeActionOrCommand>> {
        let uri = &params.text_document.uri;
        let Some(doc) = self.documents.get(uri) else {
            return Ok(Vec::new());
        };
        let Some(path) = uri_to_path(uri) else {
            return Ok(Vec::new());
        };
        let key = key_of(&self.root, &resolve_path(&path));
        let settings = self.resolver.for_path(&key)?;
        let index = LineIndex::new(&doc.text);
        let target = CodeActionTarget {
            uri,
            key: &key,
            text: &doc.text,
            index: &index,
            findings: &doc.findings,
            settings: &settings,
        };
        code_actions_for_range(&target, params, self.encoding, &mut self.vale)
    }

    /// Returns rule documentation hover info for the stored snapshot referenced by `params`.
    pub(super) fn hover(&mut self, params: &HoverParams) -> Option<Hover> {
        let pos = &params.text_document_position_params;
        let uri = &pos.text_document.uri;
        let doc = self.documents.get(uri)?;
        let path = uri_to_path(uri)?;
        let key = key_of(&self.root, &resolve_path(&path));
        let settings = self.resolver.for_path(&key).ok()?;
        let index = LineIndex::new(&doc.text);
        hover_for_position(&doc.text, &index, &doc.findings, &settings, pos.position, self.encoding)
    }
}
