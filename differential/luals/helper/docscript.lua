-- The build script of `lua-language-server --doc`, which `Lua.docScriptPath` loads.
-- It replaces the export of the globals with a walk over the doc comments of every file of the workspace.
-- `TSLY_MODE=scan` prints, for each file, the lines that doc comments cover and the comment texts with their places.
-- `TSLY_MODE=describe` prints every description that the hover of LuaLS gives (`core.hover.description`).
-- It reads the description that the hover shows, not the `rawdesc` of the export.
-- The `rawdesc` omits the `@*param*` entries and the blank line after each.
-- That blank line decides whether four spaces start a code block.
-- Each result is one line, `TSLY<TAB><json>`, in the output of the server.
local files = require 'files'
local guide = require 'parser.guide'
local json = require 'json'
local ws = require 'workspace'
local getDesc = require 'core.hover.description'

local mode = os.getenv 'TSLY_MODE'

-- The keys that point away from the doc node.
local AWAY = {
    parent = true, bindSource = true, bindGroup = true, bindDocs = true, bindComments = true,
    comment = true, special = true, next = true, last = true, node = true, ref = true,
}

local function isDoc(node)
    return type(node) == 'table' and type(node.type) == 'string' and node.type:sub(1, 4) == 'doc.'
end

local function children(node, visit)
    for key, value in pairs(node) do
        if type(value) == 'table' and not AWAY[key] then
            if isDoc(value) then
                if value.parent == node then
                    visit(value)
                end
            else
                for _, item in ipairs(value) do
                    if isDoc(item) and (item.parent == node or item.parent == value) then
                        visit(item)
                    end
                end
            end
        end
    end
end

local function row(position)
    local line = guide.rowColOf(position)
    return line + 1
end

local function column(position)
    local _, col = guide.rowColOf(position)
    return col
end

local function relative(uri, root)
    if uri:sub(1, #root) ~= root then
        return nil
    end
    return (uri:sub(#root + 1):gsub('^/', ''))
end

local function walkFile(uri, root, out)
    local state = files.getState(uri)
    local ast = state and state.ast
    local path = relative(uri, root)
    if not path or not ast or not ast.docs then
        return
    end
    local seen = {}
    local lines, texts, sources = {}, {}, {}
    local function text(owner, comment, kind, bound)
        if type(comment) == 'table' and type(comment.text) == 'string' then
            texts[#texts + 1] = {
                from = row(comment.start), to = row(comment.finish),
                col = column(comment.start), end_col = column(comment.finish),
                text = comment.text, kind = kind, bound = bound, owner = owner.type,
            }
        end
    end
    local function visit(node)
        if seen[node] then
            return
        end
        seen[node] = true
        if node.start and node.finish then
            for line = row(node.start), row(node.finish) do
                lines[line] = true
            end
        end
        if node.type == 'doc.comment' then
            text(node, node.comment, 'comment', node.bindSource ~= nil)
        elseif type(node.comment) == 'string' then
            -- The comment of a value of `---|`, which has no place of its own.
            texts[#texts + 1] = {
                from = row(node.start), to = row(node.start), col = 0, end_col = 0,
                text = node.comment, kind = 'enum', bound = true, owner = node.type,
            }
        elseif node.comment then
            text(node, node.comment, 'tail', true)
        end
        if mode == 'describe' then
            sources[#sources + 1] = node
            if node.bindSource then
                sources[#sources + 1] = node.bindSource
            end
        end
        children(node, visit)
    end
    for _, doc in ipairs(ast.docs) do
        visit(doc)
    end
    if mode == 'scan' then
        local list = {}
        for line in pairs(lines) do
            list[#list + 1] = line
        end
        table.sort(list)
        print('TSLY\t' .. json.encode { kind = 'scan', file = path, lines = list, texts = texts })
        return
    end
    -- A block of doc comments that no symbol follows has no hover.
    -- The script gives it the description of a symbol that these comments bind to.
    -- That symbol is a function when the block has `@param` or `@return`, and a local variable otherwise.
    -- A comment after code binds to that code, so it is no part of the block.
    local text = files.getText(uri) or ''
    local lineText, count = {}, 0
    for line in (text .. '\n'):gmatch '([^\n]*)\n' do
        count = count + 1
        lineText[count] = line
    end
    local function afterCode(line)
        local before = (lineText[line] or ''):match '^(.-)%-%-'
        return before ~= nil and before:find '%S' ~= nil
    end
    local group, unbound, isFunction, last = {}, false, false, nil
    local function flush()
        if #group > 0 and unbound then
            sources[#sources + 1] = {
                type = isFunction and 'function' or 'local', bindDocs = group, parent = ast,
            }
        end
        group, unbound, isFunction, last = {}, false, false, nil
    end
    for _, doc in ipairs(ast.docs) do
        if afterCode(row(doc.start)) then
            flush()
        else
            if last and row(doc.start) > last + 1 then
                flush()
            end
            group[#group + 1] = doc
            unbound = unbound or (doc.type == 'doc.comment' and doc.bindSource == nil)
            isFunction = isFunction or doc.type == 'doc.param' or doc.type == 'doc.return'
            last = row(doc.finish)
        end
    end
    flush()
    local done = {}
    for _, source in ipairs(sources) do
        if not done[source] then
            done[source] = true
            local ok, desc = pcall(getDesc, source)
            if ok and type(desc) == 'string' and desc ~= '' and not out[desc] then
                out[desc] = true
                print('TSLY\t' .. json.encode { kind = 'desc', file = path, desc = desc })
            end
        end
    end
end

export.gatherGlobals = function()
    return {}
end

export.makeDocs = function()
    local root = ws.rootUri
    local out = {}
    local uris = {}
    for uri in files.eachFile() do
        uris[#uris + 1] = uri
    end
    table.sort(uris)
    for _, uri in ipairs(uris) do
        local ok, err = pcall(walkFile, uri, root, out)
        if not ok then
            print('TSLYERR\t' .. tostring(uri) .. '\t' .. tostring(err))
        end
    end
    return { { name = 'LuaLS', type = 'luals.config', defines = {}, fields = {} } }
end

export.serializeAndExport = function()
    return true, { 'doc.json', 'doc.md' }
end
