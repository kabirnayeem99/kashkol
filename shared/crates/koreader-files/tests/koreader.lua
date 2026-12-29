-- Runs KOReader's own checksum and record lookup. Only the parts that need the
-- device are replaced.
-- luajit koreader.lua <koreader> <docsettings> <hash> <preferred> md5|open <book>
local ko, dir_root, hash_root, preferred, command, book = unpack(arg)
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
extract("frontend/util.lua", "function util.partialMD5", "function util.partialMD5",
    { util = util, lshift = bit.lshift, md5 = require("ffi/sha2").md5 })
package.loaded.util = util

if command == "md5" then
    io.write(util.partialMD5(book))
    return
end

-- DocSettings removes what it cannot read
os.remove = function() return true end
local quiet = function() end
package.loaded.logger = { dbg = quiet, info = quiet, warn = quiet, err = quiet }
package.loaded.dump = require("dump")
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
}
io.write(require("docsettings"):open(book).source_candidate or "")
