// SPDX-License-Identifier: MIT
"use strict";

const { spawn } = require("child_process");
const fs = require("fs");
const path = require("path");
const vscode = require("vscode");

const DEBOUNCE_MS = 80;
const REQUEST_TIMEOUT_MS = 10000;
const SHUTDOWN_TIMEOUT_MS = 800;
const METHOD_NOT_FOUND = -32601;
const WATCH_GLOB = "**/{.tersely.toml,pyproject.toml,tersely-suppressions.json}";

let activeController = null;

function resolveBinary(extensionPath, configuredPath) {
  const explicit = String(configuredPath || "").trim();
  if (explicit) {
    return explicit;
  }
  const suffix = process.platform === "win32" ? ".exe" : "";
  const binName = `tersely${suffix}`;
  const candidates = [
    path.join(extensionPath, "..", "..", "target", "release", binName),
    path.join(extensionPath, "..", "..", "target", "debug", binName),
  ];
  for (const candidate of candidates) {
    if (fs.existsSync(candidate)) {
      return candidate;
    }
  }
  return binName;
}

function buildServerArgs(config) {
  const args = ["lsp"];
  const cfgPath = String(config.get("config", "") || "").trim();
  if (cfgPath) {
    args.push("--config", cfgPath);
  }
  if (config.get("isolated", false)) {
    args.push("--isolated");
  }
  return args;
}

function toVsCodeSeverity(severity) {
  switch (severity) {
    case 1:
      return vscode.DiagnosticSeverity.Error;
    case 2:
      return vscode.DiagnosticSeverity.Warning;
    case 3:
      return vscode.DiagnosticSeverity.Information;
    case 4:
      return vscode.DiagnosticSeverity.Hint;
    default:
      return vscode.DiagnosticSeverity.Warning;
  }
}

function toVsCodeRange(range) {
  return new vscode.Range(
    range.start.line,
    range.start.character,
    range.end.line,
    range.end.character,
  );
}

function toLspRange(range) {
  return {
    start: { line: range.start.line, character: range.start.character },
    end: { line: range.end.line, character: range.end.character },
  };
}

function toVsCodeActionKind(kind) {
  if (!kind) {
    return vscode.CodeActionKind.QuickFix;
  }
  if (kind === "quickfix") {
    return vscode.CodeActionKind.QuickFix;
  }
  if (kind.startsWith("source.fixAll.")) {
    const suffix = kind.slice("source.fixAll.".length);
    return vscode.CodeActionKind.SourceFixAll.append(suffix);
  }
  if (kind === "source.fixAll") {
    return vscode.CodeActionKind.SourceFixAll;
  }
  return vscode.CodeActionKind.Empty.append(kind);
}

function toVsCodeDiagnostic(item) {
  const diag = new vscode.Diagnostic(
    toVsCodeRange(item.range),
    item.message,
    toVsCodeSeverity(item.severity),
  );
  diag.source = item.source || "tersely";
  if (item.code !== undefined && item.code !== null) {
    diag.code = item.code;
  }
  return diag;
}

function extractHoverText(contents) {
  if (typeof contents === "string") {
    return contents;
  }
  if (contents && typeof contents.value === "string") {
    return contents.value;
  }
  if (Array.isArray(contents)) {
    return contents
      .map((part) => (typeof part === "string" ? part : part.value || ""))
      .filter(Boolean)
      .join("\n\n");
  }
  return "";
}

class LspClient {
  constructor(binary, args, output, onDiagnostics) {
    this.binary = binary;
    this.args = args;
    this.output = output;
    this.onDiagnostics = onDiagnostics;
    this.proc = null;
    this.buffer = Buffer.alloc(0);
    this.nextId = 1;
    this.pending = new Map();
    this.stopping = false;
  }

  start(workspaceFolders) {
    this.proc = spawn(this.binary, this.args, { stdio: ["pipe", "pipe", "pipe"] });
    this.proc.stdout.on("data", (chunk) => this.handleChunk(chunk));
    this.proc.stderr.on("data", (chunk) => {
      this.output.appendLine(`[stderr] ${chunk.toString("utf8").trimEnd()}`);
    });
    this.proc.on("error", (err) => {
      this.output.appendLine(`[error] ${err.message}`);
      this.rejectAll(err);
    });
    this.proc.on("exit", (code, signal) => {
      if (!this.stopping) {
        this.output.appendLine(`[exit] code=${code} signal=${signal}`);
      }
      this.rejectAll(new Error(`tersely lsp exited (${code})`));
    });

    const folders = (workspaceFolders || []).map((folder) => ({
      uri: folder.uri.toString(),
      name: folder.name,
    }));
    return this.request("initialize", {
      processId: process.pid,
      workspaceFolders: folders.length > 0 ? folders : null,
      rootUri: folders.length > 0 ? folders[0].uri : null,
      capabilities: {
        workspace: {
          didChangeWatchedFiles: { dynamicRegistration: true },
        },
        general: {
          positionEncodings: ["utf-16"],
        },
      },
    }).then((result) => {
      this.notify("initialized", {});
      return result;
    });
  }

  rejectAll(err) {
    for (const entry of this.pending.values()) {
      clearTimeout(entry.timer);
      entry.reject(err);
    }
    this.pending.clear();
  }

  sendMessage(payload) {
    if (!this.proc || !this.proc.stdin || !this.proc.stdin.writable) {
      return;
    }
    const body = Buffer.from(JSON.stringify({ jsonrpc: "2.0", ...payload }), "utf8");
    const header = Buffer.from(`Content-Length: ${body.length}\r\n\r\n`, "ascii");
    this.proc.stdin.write(Buffer.concat([header, body]));
  }

  request(method, params) {
    if (!this.proc || this.stopping) {
      return Promise.reject(new Error("LSP client is not running"));
    }
    const id = this.nextId;
    this.nextId += 1;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`LSP request timed out: ${method}`));
      }, REQUEST_TIMEOUT_MS);
      this.pending.set(id, { resolve, reject, timer });
      this.sendMessage({ id, method, params });
    });
  }

  notify(method, params) {
    if (!this.proc) {
      return;
    }
    this.sendMessage({ method, params });
  }

  handleChunk(chunk) {
    this.buffer = Buffer.concat([this.buffer, chunk]);
    while (true) {
      const headerEnd = this.buffer.indexOf("\r\n\r\n");
      if (headerEnd === -1) {
        return;
      }
      const headerText = this.buffer.subarray(0, headerEnd).toString("ascii");
      const match = /^content-length:\s*(\d+)/im.exec(headerText);
      if (!match) {
        this.buffer = Buffer.alloc(0);
        return;
      }
      const contentLength = Number(match[1]);
      const bodyStart = headerEnd + 4;
      if (this.buffer.length < bodyStart + contentLength) {
        return;
      }
      const rawBody = this.buffer.subarray(bodyStart, bodyStart + contentLength).toString("utf8");
      this.buffer = this.buffer.subarray(bodyStart + contentLength);
      let msg = null;
      try {
        msg = JSON.parse(rawBody);
      } catch (err) {
        this.output.appendLine(`[parse-error] ${err.message}`);
        continue;
      }
      this.handleMessage(msg);
    }
  }

  handleMessage(msg) {
    const hasId = msg.id !== undefined && msg.id !== null;
    if (hasId && !msg.method) {
      const entry = this.pending.get(msg.id);
      if (!entry) {
        return;
      }
      this.pending.delete(msg.id);
      clearTimeout(entry.timer);
      if (msg.error) {
        entry.reject(new Error(msg.error.message || "LSP request failed"));
      } else {
        entry.resolve(msg.result);
      }
      return;
    }
    if (hasId && msg.method) {
      if (msg.method === "client/registerCapability") {
        this.sendMessage({ id: msg.id, result: null });
      } else {
        this.sendMessage({
          id: msg.id,
          error: { code: METHOD_NOT_FOUND, message: `Unsupported client method: ${msg.method}` },
        });
      }
      return;
    }
    if (msg.method === "textDocument/publishDiagnostics" && msg.params) {
      this.onDiagnostics(msg.params);
      return;
    }
    if (msg.method === "window/logMessage" && msg.params) {
      this.output.appendLine(msg.params.message || "");
    }
  }

  async stop() {
    if (!this.proc || this.stopping) {
      return;
    }
    const child = this.proc;
    const shutdownPromise = new Promise((resolve) => {
      const timer = setTimeout(resolve, SHUTDOWN_TIMEOUT_MS);
      this.pending.set(this.nextId, {
        resolve: () => {
          clearTimeout(timer);
          resolve();
        },
        reject: () => {
          clearTimeout(timer);
          resolve();
        },
        timer,
      });
      const reqId = this.nextId;
      this.nextId += 1;
      this.sendMessage({ id: reqId, method: "shutdown", params: null });
    });
    this.stopping = true;
    await shutdownPromise;
    this.notify("exit", null);
    if (child.stdin && !child.stdin.destroyed) {
      child.stdin.end();
    }
    await new Promise((resolve) => {
      if (child.exitCode !== null || child.signalCode !== null) {
        resolve();
        return;
      }
      const killTimer = setTimeout(() => {
        child.kill();
        resolve();
      }, 300);
      child.once("exit", () => {
        clearTimeout(killTimer);
        resolve();
      });
    });
    this.rejectAll(new Error("LSP client stopped"));
    this.proc = null;
  }
}

class TerselyController {
  constructor(context) {
    this.context = context;
    this.output = vscode.window.createOutputChannel("Tersely");
    this.diagnostics = vscode.languages.createDiagnosticCollection("tersely");
    this.client = null;
    this.openDocs = new Set();
    this.debounceTimers = new Map();
    this.startPromise = null;
  }

  async start() {
    if (this.startPromise) {
      return this.startPromise;
    }
    this.startPromise = (async () => {
      await this.stopClient();
      const cfg = vscode.workspace.getConfiguration("tersely");
      const binary = resolveBinary(this.context.extensionPath, cfg.get("path", ""));
      const args = buildServerArgs(cfg);
      this.output.appendLine(`Starting ${binary} ${args.join(" ")}`);
      const client = new LspClient(binary, args, this.output, (params) => this.applyDiagnostics(params));
      this.client = client;
      try {
        await client.start(vscode.workspace.workspaceFolders);
        for (const doc of vscode.workspace.textDocuments) {
          this.syncOpen(doc);
        }
      } catch (err) {
        this.output.appendLine(`Failed to start tersely lsp: ${err.message}`);
        this.client = null;
      } finally {
        this.startPromise = null;
      }
    })();
    return this.startPromise;
  }

  async stopClient() {
    for (const pending of this.debounceTimers.values()) {
      clearTimeout(pending.timer);
    }
    this.debounceTimers.clear();
    this.openDocs.clear();
    this.diagnostics.clear();
    if (this.client) {
      const current = this.client;
      this.client = null;
      await current.stop();
    }
  }

  async dispose() {
    await this.stopClient();
    this.diagnostics.dispose();
    this.output.dispose();
  }

  applyDiagnostics(params) {
    const uri = vscode.Uri.parse(params.uri);
    const items = (params.diagnostics || []).map(toVsCodeDiagnostic);
    this.diagnostics.set(uri, items);
  }

  syncOpen(doc) {
    if (!this.client || doc.uri.scheme !== "file") {
      return;
    }
    const uriStr = doc.uri.toString();
    if (this.openDocs.has(uriStr)) {
      return;
    }
    this.openDocs.add(uriStr);
    this.client.notify("textDocument/didOpen", {
      textDocument: {
        uri: uriStr,
        languageId: doc.languageId,
        version: doc.version,
        text: doc.getText(),
      },
    });
  }

  scheduleChange(doc) {
    if (!this.client || doc.uri.scheme !== "file") {
      return;
    }
    const uriStr = doc.uri.toString();
    const prev = this.debounceTimers.get(uriStr);
    if (prev) {
      clearTimeout(prev.timer);
    }
    const timer = setTimeout(() => this.flushChange(doc), DEBOUNCE_MS);
    this.debounceTimers.set(uriStr, { timer, doc });
  }

  flushChange(doc) {
    if (!this.client || doc.uri.scheme !== "file") {
      return;
    }
    const uriStr = doc.uri.toString();
    const pending = this.debounceTimers.get(uriStr);
    if (pending) {
      clearTimeout(pending.timer);
      this.debounceTimers.delete(uriStr);
    }
    if (!this.openDocs.has(uriStr)) {
      this.syncOpen(doc);
      return;
    }
    if (pending) {
      this.client.notify("textDocument/didChange", {
        textDocument: { uri: uriStr, version: doc.version },
        contentChanges: [{ text: doc.getText() }],
      });
    }
  }

  handleSave(doc) {
    if (!this.client || doc.uri.scheme !== "file") {
      return;
    }
    this.flushChange(doc);
    this.client.notify("textDocument/didSave", {
      textDocument: { uri: doc.uri.toString() },
    });
  }

  handleClose(doc) {
    if (doc.uri.scheme !== "file") {
      return;
    }
    const uriStr = doc.uri.toString();
    const pending = this.debounceTimers.get(uriStr);
    if (pending) {
      clearTimeout(pending.timer);
      this.debounceTimers.delete(uriStr);
    }
    this.openDocs.delete(uriStr);
    this.diagnostics.delete(doc.uri);
    if (this.client) {
      this.client.notify("textDocument/didClose", {
        textDocument: { uri: uriStr },
      });
    }
  }

  handleWatchedFile(uri, changeType) {
    if (!this.client || uri.scheme !== "file") {
      return;
    }
    this.client.notify("workspace/didChangeWatchedFiles", {
      changes: [{ uri: uri.toString(), type: changeType }],
    });
  }

  async provideHover(doc, position) {
    if (!this.client || doc.uri.scheme !== "file") {
      return null;
    }
    this.syncOpen(doc);
    this.flushChange(doc);
    const result = await this.client.request("textDocument/hover", {
      textDocument: { uri: doc.uri.toString() },
      position: { line: position.line, character: position.character },
    });
    if (!result || !result.contents) {
      return null;
    }
    const text = extractHoverText(result.contents);
    if (!text) {
      return null;
    }
    const md = new vscode.MarkdownString();
    md.appendCodeblock(text, "text");
    const range = result.range ? toVsCodeRange(result.range) : undefined;
    return new vscode.Hover(md, range);
  }

  async provideCodeActions(doc, range, context) {
    if (!this.client || doc.uri.scheme !== "file") {
      return [];
    }
    this.syncOpen(doc);
    this.flushChange(doc);
    const only = context && context.only ? [context.only.value] : undefined;
    const result = await this.client.request("textDocument/codeAction", {
      textDocument: { uri: doc.uri.toString() },
      range: toLspRange(range),
      context: { diagnostics: [], only },
    });
    if (!Array.isArray(result)) {
      return [];
    }
    return result.map((item) => {
      const action = new vscode.CodeAction(item.title, toVsCodeActionKind(item.kind));
      if (typeof item.isPreferred === "boolean") {
        action.isPreferred = item.isPreferred;
      }
      if (item.edit && item.edit.changes) {
        const wsEdit = new vscode.WorkspaceEdit();
        for (const [targetUri, edits] of Object.entries(item.edit.changes)) {
          wsEdit.set(
            vscode.Uri.parse(targetUri),
            edits.map((edit) => vscode.TextEdit.replace(toVsCodeRange(edit.range), edit.newText)),
          );
        }
        action.edit = wsEdit;
      }
      return action;
    });
  }
}

async function activate(context) {
  const controller = new TerselyController(context);
  activeController = controller;

  const watcher = vscode.workspace.createFileSystemWatcher(WATCH_GLOB);
  watcher.onDidCreate((uri) => controller.handleWatchedFile(uri, 1));
  watcher.onDidChange((uri) => controller.handleWatchedFile(uri, 2));
  watcher.onDidDelete((uri) => controller.handleWatchedFile(uri, 3));

  const hoverProvider = vscode.languages.registerHoverProvider(
    { scheme: "file" },
    { provideHover: (doc, pos) => controller.provideHover(doc, pos) },
  );
  const codeActionProvider = vscode.languages.registerCodeActionsProvider(
    { scheme: "file" },
    { provideCodeActions: (doc, range, ctx) => controller.provideCodeActions(doc, range, ctx) },
    {
      providedCodeActionKinds: [
        vscode.CodeActionKind.QuickFix,
        vscode.CodeActionKind.SourceFixAll.append("tersely"),
      ],
    },
  );

  context.subscriptions.push(
    controller,
    watcher,
    hoverProvider,
    codeActionProvider,
    vscode.workspace.onDidOpenTextDocument((doc) => controller.syncOpen(doc)),
    vscode.workspace.onDidChangeTextDocument((event) => controller.scheduleChange(event.document)),
    vscode.workspace.onDidSaveTextDocument((doc) => controller.handleSave(doc)),
    vscode.workspace.onDidCloseTextDocument((doc) => controller.handleClose(doc)),
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (event.affectsConfiguration("tersely")) {
        controller.start();
      }
    }),
    vscode.commands.registerCommand("tersely.restart", () => controller.start()),
  );

  await controller.start();
}

async function deactivate() {
  if (activeController) {
    const controller = activeController;
    activeController = null;
    await controller.dispose();
  }
}

module.exports = { activate, deactivate };
