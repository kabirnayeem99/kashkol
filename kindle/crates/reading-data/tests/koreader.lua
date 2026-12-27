-- Runs KOReader's own code on the files Kashkol writes. Only the parts that
-- need the device are replaced.
-- luajit koreader.lua <koreader> <docsettings> <hash> <preferred> <command> ...
local ko, dir_root, hash_root, preferred, command, target = unpack(arg)
package.path = ko .. "/frontend/?.lua;" .. ko .. "/?.lua;" .. package.path
local bit = require("bit")

local function source(path)
    local f = assert(io.open(ko .. "/" .. path, "rb"))
    local text = f:read("*a")
    f:close()
    return text
end

-- One function, or a run of them, taken from a file that cannot be loaded here
local function extract(path, from, to, env)
    local text = source(path)
    local start = assert(text:find(from, 1, true), from)
    local last = assert(text:find(to, start, true), to)
    local finish = assert(text:find("\nend\n", last, true))
    local chunk = assert(loadstring(text:sub(start, finish + 4), path))
    setfenv(chunk, setmetatable(env, { __index = _G }))
    chunk()
end

local function quote(s) return "'" .. s:gsub("'", "'\\''") .. "'" end

local ffiutil = {}
extract("ffi/util.lua", "local function __genOrderedIndex", "function util.orderedPairs", { util = ffiutil })
ffiutil.basename = function(path) return path:match("([^/]*)$") end
ffiutil.fsyncOpenedFile = function() end
ffiutil.fsyncDirectory = function() end
package.loaded["ffi/util"] = ffiutil

package.loaded["libs/libkoreader-lfs"] = {
    attributes = function(path, what)
        local p = io.popen("stat -c '%F|%s|%Y' " .. quote(path) .. " 2>/dev/null || stat -f '%HT|%z|%m' "
            .. quote(path) .. " 2>/dev/null")
        local kind, size, mtime = (p:read("*l") or ""):match("^([^|]*)|(%d+)|(%d+)")
        p:close()
        if not kind then return nil end
        local mode = kind:lower():find("directory") and "directory" or "file"
        local all = { mode = mode, size = tonumber(size), modification = tonumber(mtime) }
        if what then return all[what] end
        return all
    end,
}

local util = {}
local env = { util = util, ffiUtil = ffiutil, lshift = bit.lshift, md5 = require("ffi/sha2").md5 }
extract("frontend/util.lua", "function util.partialMD5", "function util.partialMD5", env)
extract("frontend/util.lua", "function util.writeToFile", "function util.writeToFile", env)
util.splitFilePathName = function(file) return file:match("(.*/)(.*)") end
util.splitFileNameSuffix = function(file) return file:match("(.*)%.(.*)") end
util.makePath = function(path) os.execute("mkdir -p " .. quote(path)) end
package.loaded.util = util

local quiet = function() end
package.loaded.logger = { dbg = quiet, info = quiet, warn = quiet, err = quiet }
package.loaded.datastorage = {
    getHistoryDir = function() return "/nonexistent/history" end,
    getDocSettingsDir = function() return dir_root end,
    getDocSettingsHashDir = function() return hash_root end,
}
G_reader_settings = {
    readSetting = function(_, key, default)
        if key == "document_metadata_folder" then return preferred end
        return default
    end,
    isTrue = function() return false end,
    has = function() return false end,
    hasNot = function() return true end,
}

local dump = require("dump")
local function show(data) io.write(dump(data, nil, true)) end

if command == "dump" then
    -- What KOReader would write for what it reads in this file
    show(dofile(target))
    return
end

if command == "migrate" then
    for _, name in ipairs({ "ui/widget/notification", "ui/widget/container/widgetcontainer" }) do
        package.loaded[name] = { extend = function(_, o) o.__index = o return o end }
    end
    package.loaded.gettext = function(s) return s end
    package.loaded["ffi/util"].template = function(s, ...)
        local params = { ... }
        return (s:gsub("%%(%d)", function(i) return tostring(params[tonumber(i)]) end))
    end
    local ReaderAnnotation = require("apps/reader/modules/readerannotation")
    local ReaderBookmark = {}
    extract("frontend/apps/reader/modules/readerbookmark.lua", "function ReaderBookmark:isBookmarkAutoText",
        "function ReaderBookmark:isBookmarkAutoText",
        { ReaderBookmark = ReaderBookmark, T = package.loaded["ffi/util"].template, _ = package.loaded.gettext })
    local data = dofile(target)
    local number = function(xp) return tonumber(xp:match("%d+")) end
    local self = setmetatable({
        ui = {
            rolling = true,
            bookmark = setmetatable({ getBookmarkPageString = function(_, xp) return tostring(number(xp)) end },
                { __index = ReaderBookmark }),
            toc = { getTocTitleByPage = function() return nil end },
        },
        view = { highlight = { saved_drawer = "lighten" } },
        document = {
            isXPointerInDocument = function() return true end,
            getPageFromXPointer = function(_, xp) return number(xp) end,
            compareXPointers = function(_, a, b) return number(b) > number(a) and 1 or number(b) < number(a) and -1 or 0 end,
            hasHiddenFlows = function() return false end,
        },
    }, ReaderAnnotation)
    self:migrateToAnnotations(require("luasettings"):wrap(data))
    show(self.annotations)
    return
end

local DocSettings = require("docsettings")
local doc = DocSettings:open(target)
if command == "open" then
    io.write(doc.source_candidate or "", "\n")
    show(doc.data)
elseif command == "read-on" then
    -- As a reading session in KOReader: move, highlight, close
    doc:saveSetting("last_xpointer", "/body/DocFragment[30]/body/p[1]/text().0")
    doc:saveSetting("percent_finished", 0.75)
    local annotations = doc:readSetting("annotations")
    table.insert(annotations, {
        page = "/body/DocFragment[30]/body/p[1]/text().0",
        pos0 = "/body/DocFragment[30]/body/p[1]/text().0",
        pos1 = "/body/DocFragment[30]/body/p[1]/text().4",
        text = "made in KOReader", drawer = "lighten", color = "gray",
        datetime = "2026-12-28 09:00:00", pageno = 30,
    })
    doc:flush()
end
