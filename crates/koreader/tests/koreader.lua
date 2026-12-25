-- Runs KOReader's own calibre plugin, with stubs for its user interface, so
-- that the protocol is tested against the real client.
-- Usage: luajit koreader.lua PLUGIN_DIR INBOX_DIR PORT PASSWORD
local ffi = require("ffi")
local plugin_dir, inbox, port, password = arg[1], arg[2], tonumber(arg[3]), arg[4]
package.path = plugin_dir .. "/?.lua;" .. package.path

ffi.cdef[[
typedef struct { uint8_t len, family; uint16_t port; uint32_t addr; char zero[8]; } sockaddr_in;
int socket(int, int, int);
int connect(int, const sockaddr_in *, uint32_t);
ssize_t send(int, const char *, size_t, int);
ssize_t recv(int, char *, size_t, int);
int access(const char *, int);
int mkdir(const char *, uint16_t);
char *realpath(const char *, char *);
unsigned char *CC_SHA1(const void *, uint32_t, unsigned char *);
]]

-- JSON with the behaviour of lua-rapidjson that the plugin relies on
local json = { null = setmetatable({}, { __tostring = function() return "null" end }) }
local array_mt, object_mt = {}, {}
function json.array(t) return setmetatable(t or {}, array_mt) end
function json.object(t) return setmetatable(t or {}, object_mt) end
local function encode(v)
    local t = type(v)
    if v == json.null or v == nil then return "null" end
    if t == "number" then return v % 1 == 0 and string.format("%d", v) or string.format("%.17g", v) end
    if t == "boolean" then return tostring(v) end
    if t == "string" then
        return '"' .. v:gsub('[%c"\\]', function(c) return string.format("\\u%04x", c:byte()) end) .. '"'
    end
    assert(t == "table", "cannot encode " .. t)
    local out = {}
    if getmetatable(v) == array_mt or (getmetatable(v) ~= object_mt and #v > 0) then
        for _, x in ipairs(v) do out[#out + 1] = encode(x) end
        return "[" .. table.concat(out, ",") .. "]"
    end
    for k, x in pairs(v) do out[#out + 1] = encode(tostring(k)) .. ":" .. encode(x) end
    return "{" .. table.concat(out, ",") .. "}"
end
json.encode = encode
function json.decode(s)
    local pos = 1
    local function space() pos = s:find("%S", pos) or #s + 1 end
    local value
    local function str()
        local out = {}
        pos = pos + 1
        while true do
            local a, b = s:find('^[^"\\]+', pos)
            if a then out[#out + 1] = s:sub(a, b); pos = b + 1 end
            local c = s:sub(pos, pos)
            if c == '"' then pos = pos + 1; return table.concat(out) end
            local e = s:sub(pos + 1, pos + 1)
            assert(e ~= "u", "unicode escapes are not needed")
            out[#out + 1] = ({ n = "\n", t = "\t", r = "\r", b = "\b", f = "\f" })[e] or e
            pos = pos + 2
        end
    end
    function value()
        space()
        local c = s:sub(pos, pos)
        if c == '"' then return str() end
        if c == "{" or c == "[" then
            local is_array = c == "["
            local t = is_array and json.array() or json.object()
            pos = pos + 1; space()
            while not s:find("^[%]}]", pos) do
                if is_array then t[#t + 1] = value()
                else space(); local k = str(); space(); pos = pos + 1; t[k] = value() end
                space()
                if s:sub(pos, pos) == "," then pos = pos + 1; space() end
            end
            pos = pos + 1
            return t
        end
        for word, v in pairs({ ["true"] = true, ["false"] = false, null = json.null }) do
            if s:sub(pos, pos + #word - 1) == word then pos = pos + #word; return v end
        end
        local a, b = s:find("^[-+%d.eE]+", pos)
        assert(a, "bad JSON")
        pos = b + 1
        return tonumber(s:sub(a, b))
    end
    return value()
end
function json.dump(t, path) local f = assert(io.open(path, "w")); f:write(encode(t)); f:close() end
function json.load(path) local f = assert(io.open(path)); local s = f:read("*a"); f:close(); return json.decode(s) end
json.load_calibre = json.load

local function exists(path) return ffi.C.access(path, 0) == 0 end
local lfs = {}
function lfs.attributes(path, what)
    if not exists(path) then return nil end
    local is_dir = exists(path .. "/.")
    local a = { mode = is_dir and "directory" or "file", size = 0 }
    if not is_dir then local f = io.open(path, "rb"); a.size = f:seek("end"); f:close() end
    return what and a[what] or a
end
local util = {}
function util.fileExists(p) return lfs.attributes(p, "mode") == "file" end
function util.diskUsage() return { available = tonumber(os.getenv("FREE_SPACE")) or 5e9 } end
function util.splitFilePathName(p) return p:match("^(.*/)([^/]*)$") end
function util.makePath(p) local at = ""; for part in p:gmatch("[^/]+") do at = at .. "/" .. part; ffi.C.mkdir(at, 493) end end
function util.removeFile(p) return os.remove(p) end
function util.arrayRemove(t, keep)
    local j = 1
    for i = 1, #t do
        if keep(t, i, j) then if i ~= j then t[j] = t[i]; t[i] = nil end; j = j + 1 else t[i] = nil end
    end
end

local nothing = setmetatable({}, { __index = function() return function() end end })
local widget = { new = function(_, o) return o end }
local base = {}
function base:extend(o) self.__index = self; return setmetatable(o, self) end
function base:new(o) o = o or {}; self.__index = self; setmetatable(o, self); if o.init then o:init() end; return o end
G_reader_settings = { readSetting = function(_, k)
    return ({ inbox_dir = inbox, calibre_wireless_password = password ~= "" and password or nil })[k]
end }
local stubs = {
    ["ui/bidi"] = { filepath = function(s) return s end, ltr = function(s) return s end },
    ["search"] = nothing, ["ui/widget/confirmbox"] = widget, ["ui/widget/inputdialog"] = widget,
    ["ui/widget/infomessage"] = widget, ["device"] = { model = "KindlePaperWhite4" },
    ["ffi/util"] = {
        template = function(s, ...) local a = { ... }; return (s:gsub("%%(%d)", function(i) return tostring(a[tonumber(i)]) end)) end,
        realpath = function(p) local r = ffi.C.realpath(p, nil); return r ~= nil and ffi.string(r) or nil end,
        basename = function(p) return p:match("[^/]*$") end,
    },
    ["ui/network/manager"] = nothing, ["readcollection"] = { coll = {} }, ["ui/trapper"] = nothing,
    ["ui/uimanager"] = nothing, ["ui/widget/container/widgetcontainer"] = base,
    ["libs/libkoreader-lfs"] = lfs,
    ["logger"] = { dbg = function() end, info = function() end, warn = function(...) io.stderr:write("KOReader: ", table.concat({ tostring((...)), tostring((select(2, ...))) }, " "), "\n") end },
    ["rapidjson"] = json, ["util"] = util, ["gettext"] = function(s) return s end,
    ["ffi/sha2"] = { sha1 = function(s)
        local md = ffi.new("unsigned char[20]"); ffi.C.CC_SHA1(s, #s, md)
        return (ffi.string(md, 20):gsub(".", function(c) return string.format("%02x", c:byte()) end))
    end },
    ["ui/time"] = { now = os.clock, since = function(t) return os.clock() - t end, to_ms = function(t) return t * 1000 end },
    ["version"] = { getCurrentRevision = function() return "test" end }, ["ffi/zeromq_h"] = true,
    ["apps/filemanager/filemanager"] = {},
    ["datastorage"] = { getDataDir = function() return inbox end, getSettingsDir = function() return inbox end },
}
for name, m in pairs(stubs) do package.preload[name] = function() return m end end

local fd = ffi.C.socket(2, 1, 0)
local addr = ffi.new("sockaddr_in", { len = 16, family = 2, port = bit.rshift(bit.bswap(port), 16), addr = 0x0100007f })
assert(ffi.C.connect(fd, addr, 16) == 0, "cannot connect")

local Metadata = require("metadata")
Metadata:init(inbox)
local client = require("wireless"):new()
client.re = function() end
client.calibre_socket = { send = function(_, s)
    local at = 0
    while at < #s do
        local n = tonumber(ffi.C.send(fd, s:sub(at + 1), #s - at, 0))
        assert(n > 0, "cannot send")
        at = at + n
    end
end }
client.calibre_socket.receiveCallback = client:JSONReceiveCallback()

-- Odd sizes, so that messages and books are split at awkward places
local sizes, i = { 1, 7, 4096, 3, 1000 }, 0
local buf = ffi.new("char[4096]")
while not client.disconnected_by_server and not client.invalid_password do
    i = i % #sizes + 1
    local n = tonumber(ffi.C.recv(fd, buf, sizes[i], 0))
    if n <= 0 then os.exit(3) end
    client.calibre_socket.receiveCallback({ ffi.string(buf, n) })
end
os.exit(client.invalid_password and 4 or 0)
