-- Runs KOReader's own file browser code outside KOReader and prints the list.
-- Usage: luajit koreader_harness.lua KOREADER_DIR SPEC
-- Only widgets and device code are replaced. SPEC may carry a fake file system.
local root, spec = arg[1], dofile(arg[2])
package.path = root .. "/?.lua;" .. root .. "/frontend/?.lua;" .. package.path

local function stub(name, value) package.preload[name] = function() return value end end
local function source(path) return assert(io.open(root .. "/frontend/" .. path)):read("*a") end
-- Takes a few functions out of a module whose other code needs a running KOReader.
local function extract(path, env, ...)
    local text = source(path)
    for _, name in ipairs({...}) do
        local body = assert(text:match("\n(function " .. name:gsub("%p", "%%%0") .. "%(.-\nend)\n"), name)
        local chunk = assert(loadstring(body))
        setfenv(chunk, setmetatable(env, { __index = _G }))
        chunk()
    end
    return env
end

if spec.fake then
    local fake = spec.fake
    stub("libs/libkoreader-lfs", {
        currentdir = function() return "." end,
        dir = function(path)
            local names, i = assert(fake.dirs[path], "cannot open " .. path), 0
            return function() i = i + 1 return names[i] end
        end,
        attributes = function(path, key)
            local attr = fake.attr[path]
            if not attr then return nil end
            if key then return attr[key] end
            local copy = {}
            for k, v in pairs(attr) do copy[k] = v end
            return copy
        end,
    })
    local ffi = require("ffi")
    ffi.cdef("int strcoll(const char *, const char *);")
    stub("ffi/util", {
        basename = function(path) return path:match("[^/]*$") end,
        strcoll = function(a, b)
            if spec.case_insensitive then a, b = a:lower(), b:lower() end
            return ffi.C.strcoll(a, b) < 0
        end,
        template = function(text, ...)
            local values = {...}
            return (text:gsub("%%(%d)", function(i) return tostring(values[tonumber(i)]) end))
        end,
    })
    stub("ffi/utf8proc", {})
    stub("ffi/sha2", {})
else
    -- KOReader's own environment; it logs what it loads.
    print = function() end
    require("setupkoenv")
end
-- Nothing may be changed on disk; KOReader removes progress files it rejects.
os.remove = function() return true end

local function settings(values)
    return {
        readSetting = function(_, key, default)
            if values[key] == nil then values[key] = default end
            return values[key]
        end,
        saveSetting = function(_, key, value) values[key] = value end,
        isTrue = function(_, key) return values[key] == true end,
        isFalse = function(_, key) return values[key] == false end,
        nilOrTrue = function(_, key) return values[key] ~= false end,
    }
end
G_reader_settings = settings(spec.settings)
G_defaults = settings({ DALPHA_SORT_CASE_INSENSITIVE = spec.case_insensitive })

local gettext = setmetatable({ pgettext = function(_, s) return s end }, { __call = function(_, s) return s end })
stub("gettext", gettext)
local silent = function() end
stub("logger", { dbg = silent, info = silent, warn = silent, err = silent })
stub("datastorage", {
    getHistoryDir = function() return spec.data_dir .. "/history" end,
    getDocSettingsDir = function() return spec.data_dir .. "/docsettings" end,
    getDocSettingsHashDir = function() return spec.data_dir .. "/hashdocsettings" end,
})
stub("datetime", { secondsToDateTime = tostring })
stub("ui/bidi", { filename = tostring, directory = tostring, mirroredUILayout = function() return false end })
stub("device", { screen = {} })
stub("ui/event", {})
stub("ui/uimanager", {})
stub("readcollection", { isFileInCollections = function() return false end })
stub("ui/widget/menu", {
    extend = function(self, o)
        o = o or {}
        setmetatable(o, self)
        self.__index = self
        return o
    end,
})

local util = require("util")
local file_util = extract("apps/filemanager/filemanagerutil.lua",
    { filemanagerutil = {}, util = util }, "filemanagerutil.splitFileNameType").filemanagerutil
stub("apps/filemanager/filemanagerutil", file_util)

for module, class in pairs({ credocument = "CreDocument", pdfdocument = "PdfDocument",
                             djvudocument = "DjvuDocument", picdocument = "PicDocument" }) do
    local env = extract("document/" .. module .. ".lua", { [class] = {} }, class .. ":register")
    env[class].provider = module
    stub("document/" .. module, env[class])
end
for _, name in ipairs({ "imageviewer", "textviewer" }) do
    stub("ui/widget/" .. name, {
        register = function(_, registry) registry:addAuxProvider({ provider = name, order = 1 }) end,
    })
end

local DocumentRegistry = require("document/documentregistry")
DocumentRegistry.openDocument = silent
local BookList = require("ui/widget/booklist")
local DocSettings = require("docsettings")
local FileChooser = require("ui/widget/filechooser")
FileChooser.file_filter = function(filename) return DocumentRegistry:hasProvider(filename) end

local document = extract("document/document.lua", { Document = {} }, "Document:getProps").Document
local BookInfo = extract("apps/filemanager/filemanagerbookinfo.lua", {
    BookInfo = { props = { "title", "authors", "series", "series_index", "language", "keywords", "description" } },
    BookList = BookList, DocSettings = DocSettings, DocumentRegistry = DocumentRegistry,
    Document = document, filemanagerutil = file_util,
}, "BookInfo.extendProps", "BookInfo:getDocProps").BookInfo
FileChooser.ui = {
    bookinfo = setmetatable({ ui = {} }, { __index = BookInfo }),
    folder_shortcuts = { hasFolderShortcut = silent },
}

local ok, items = pcall(FileChooser.genItemTableFromPath, FileChooser, spec.folder)
if not ok then
    io.stderr:write(items, "\n")
    os.exit(items:match("invalid order function") and 3 or 1)
end
for _, item in ipairs(items) do
    if not item.is_go_up then
        local opened, percent, status = 0, "", ""
        if item.is_file then
            local info = BookList.getBookInfo(item.path)
            opened = info.been_opened and 1 or 0
            if type(info.percent_finished) == "number" then
                percent = string.format("%.6f", info.percent_finished)
            end
            status = BookList.getBookStatus(item.path)
        end
        local path = item.is_file and item.path or item.path:gsub("/$", "")
        io.write(item.is_file and "book" or "folder", "\t", opened, "\t", percent, "\t", status, "\t", path, "\n")
    end
end
