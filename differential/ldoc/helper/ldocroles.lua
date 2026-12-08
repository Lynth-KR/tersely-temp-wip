-- Runs LDoc on copies of Lua files and prints what LDoc renders, as frames for `oracle.py`.
--
-- Run it as `lua ldocroles.lua FORMAT FILE...`.
-- FORMAT is the `format` of the `config.ld`, such as `plain`, `markdown` or `lunamark`.
-- LDoc gives no position inside a comment.
-- So the program appends the word `tsly<line>z` to each line of a doc comment that has text.
-- Then it runs LDoc with the HTML output and prints the pages.
--
-- The output holds one frame for each file.
-- A frame has the lines `FILE`, `STATUS`, `MARKED`, `HEADS`, `ERR`, one `PAGE` for each page, and `END`.
-- `STATUS` is `ok`, `failed` or `timeout`.
-- `MARKED` lists the numbers of the lines with a word, and `HEADS` lists the numbers of the tag lines without one.
-- `ERR` and `PAGE` give a byte count, and the bytes follow.
--
-- A word takes the place of text, and that can change what LDoc does.
-- So the program leaves four kinds of line without a word.
-- The first is a line of dashes only, because LDoc skips an empty first line of a comment.
-- The second is the line that opens a `--[[--` block when nothing follows the opener.
-- The third is the line `]]` that closes a block.
-- The fourth is a tag line without text in its value, such as `@param x` or `@usage`.
-- LDoc shows no text of a tag line like that, so the oracle reads it as markup.

local lang = require("ldoc.lang").lua

local WORD = " tsly%dz"
local WORK = "/tmp/ldocroles"

-- The parts that the head of a tag takes before the text of its value.
-- A `type` is one word, and a `name` is the first run of letters, digits and `_`, `.` or `:`.
-- This follows `Item.check_tag` and `Item:split_param` in `ldoc/doc.lua`, and the aliases in `ldoc.lua`.
-- A tag with an identifier, a class or a file holds only that word.
-- A word after it changes the tag, as in `@class module`.
local HEAD = {
    param = { "name" },
    field = { "name" },
    string = { "name" },
    number = { "name" },
    int = { "name" },
    bool = { "name" },
    func = { "name" },
    tab = { "name" },
    thread = { "name" },
    tparam = { "type", "name" },
    tfield = { "type", "name" },
    treturn = { "type" },
}
for _, tag in ipairs({
    "include", "class", "name", "pragma", "alias",
    "module", "script", "example", "topic", "submodule", "classmod", "file",
    "function", "lfunction", "table", "section", "type", "annotation", "factory",
}) do
    HEAD[tag] = { "word" }
end

local function quote(text)
    return "'" .. text:gsub("'", "'\\''") .. "'"
end

local function read_all(path)
    local file = assert(io.open(path, "rb"))
    local text = file:read("a")
    file:close()
    return text
end

local function write_all(path, text)
    local file = assert(io.open(path, "wb"))
    file:write(text)
    file:close()
end

local function split_lines(text)
    local lines = {}
    for line in (text .. "\n"):gmatch("(.-)\n") do
        lines[#lines + 1] = line
    end
    if lines[#lines] == "" then
        lines[#lines] = nil
    end
    return lines
end

local function is_comment(line)
    return line:match("^%s*%-%-") ~= nil
end

-- Takes the parts of `pending` from the start of `text`, and returns what is left of the text and the parts that are
-- still pending.
-- The text is `nil` when it holds no more part.
local function take(text, pending)
    local index = 1
    while #pending > 0 do
        local first, last = text:find(pending[1] == "name" and "[%w_%.:]+" or "%S+", index)
        if not first then
            return nil, pending
        end
        index = last + 1
        table.remove(pending, 1)
    end
    return text:sub(index), pending
end

-- Tells what a line of the text of a comment holds: `text` that LDoc shows, only the `head` of a tag, or `none`.
-- `pending` holds the parts that the head of the last tag still lacks.
-- A line that holds nothing else completes the head.
-- The function also returns the parts that the head still lacks after the line.
local function kind_of(body, pending)
    local tag, rest = body:match("^%s*@(%w+)(.*)")
    if tag then
        rest = rest:gsub("^%[[^%]]*%]", "")
        pending = { table.unpack(HEAD[tag] or {}) }
        body = rest
    elseif not body:find("%S") then
        return "none", pending
    end
    local left
    left, pending = take(body, pending)
    if left and left:find("%S") then
        return "text", pending
    end
    return "head", pending
end

-- Returns the numbers of the lines to mark in the doc comments of `lines`.
-- It also returns the numbers of the lines that hold only the head of a tag.
-- This follows `parse_file` in `ldoc/parse.lua`.
-- A run of comment lines is one comment, and the first line says whether LDoc takes it as a doc comment.
-- A block comment that opens with `--[[--` runs to the next line that holds its closing brackets.
local function marked_lines(lines)
    local marked, heads = {}, {}
    local index = 1
    while index <= #lines do
        if not is_comment(lines[index]) then
            index = index + 1
        else
            local first = lines[index]:match("^%s*(.*)") .. "\n"
            local doc, block = lang:start_comment(first)
            local last = index
            local closer
            if doc and block then
                local equals = first:match("^%-%-%[(=*)%[")
                closer = index + 1
                while closer <= #lines and not lines[closer]:find("%]" .. equals .. "%]") do
                    closer = closer + 1
                end
                last = math.min(closer, #lines)
            end
            while last < #lines and is_comment(lines[last + 1]) do
                last = last + 1
            end
            if doc then
                local pending = {}
                for number = index, last do
                    local line = lines[number]
                    local body
                    if block and number == index then
                        body = first:gsub(lang.block_comment, "")
                    elseif block and number == closer then
                        body = line:find("^%s*%-*%]=*%]%s*$") and "" or "x"
                    elseif block and number < closer then
                        body = line
                    else
                        body = line:gsub("^%s*%-%-+", "")
                    end
                    local kind
                    kind, pending = kind_of(body, pending)
                    if kind == "text" then
                        marked[#marked + 1] = number
                    elseif kind == "head" then
                        heads[#heads + 1] = number
                    end
                end
            end
            index = last + 1
        end
    end
    return marked, heads
end

local function mark(lines, numbers)
    local copy = {}
    for number, line in ipairs(lines) do
        copy[number] = line
    end
    for _, number in ipairs(numbers) do
        local line = copy[number]
        local carriage = line:match("\r$") or ""
        copy[number] = line:sub(1, #line - #carriage) .. WORD:format(number) .. carriage
    end
    return table.concat(copy, "\n") .. "\n"
end

local function find_pages(folder)
    local pages = {}
    local listing = io.popen("find " .. quote(folder) .. " -type f -name '*.html' | sort")
    for path in listing:lines() do
        pages[#pages + 1] = path
    end
    listing:close()
    return pages
end

local function frame(path, format, count)
    local lines = split_lines(read_all(path))
    local numbers, heads = marked_lines(lines)
    local folder = WORK .. "/" .. count
    local name = path:match("[^/]*$")
    os.execute("rm -rf " .. quote(folder) .. " && mkdir -p " .. quote(folder))
    -- A copy in the folder of the configuration can hide a module that LDoc loads, such as `lfs.lua`.
    os.execute("mkdir -p " .. quote(folder .. "/src"))
    write_all(folder .. "/src/" .. name, mark(lines, numbers))
    write_all(
        folder .. "/config.ld",
        ("project = 'p'\nfile = %q\nformat = %q\ndir = 'out'\nall = true\nignore = true\n"):format(
            folder .. "/src/" .. name,
            format
        )
    )
    local command = ("cd %s && timeout -k 2 10 ldoc . > log 2>&1"):format(quote(folder))
    local _, _, code = os.execute(command)
    local status = code == 0 and "ok" or (code == 124 and "timeout" or "failed")
    io.write("FILE ", path, "\n", "STATUS ", status, "\n", "MARKED ", table.concat(numbers, ","), "\n",
        "HEADS ", table.concat(heads, ","), "\n")
    local log = read_all(folder .. "/log")
    io.write("ERR ", #log, "\n", log, "\n")
    if status == "ok" then
        for _, page in ipairs(find_pages(folder .. "/out")) do
            local text = read_all(page)
            io.write("PAGE ", page:sub(#folder + 2), " ", #text, "\n", text, "\n")
        end
    end
    io.write("END\n")
    os.execute("rm -rf " .. quote(folder))
end

local format = arg[1]
for count = 2, #arg do
    frame(arg[count], format, count)
end
