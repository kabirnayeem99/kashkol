# The OpenType layout tables. A subtable has the fields of its own lookup type
# and format only; they are all listed on one class.

class Coverage:
    glyphs: list[str]

_Coverage = Coverage

class ClassDef:
    classDefs: dict[str, int]

class Anchor:
    XCoordinate: int

class BaseRecord:
    BaseAnchor: list[Anchor | None]

_BaseRecord = BaseRecord

class BaseArray:
    BaseRecord: list[_BaseRecord]
    BaseCount: int

_BaseArray = BaseArray

class ComponentRecord:
    LigatureAnchor: list[Anchor | None]

_ComponentRecord = ComponentRecord

class LigatureAttach:
    ComponentRecord: list[_ComponentRecord]

_LigatureAttach = LigatureAttach

class LigatureArray:
    LigatureAttach: list[_LigatureAttach]

_LigatureArray = LigatureArray

class EntryExitRecord:
    EntryAnchor: Anchor | None
    ExitAnchor: Anchor | None

_EntryExitRecord = EntryExitRecord

class Value:
    XPlacement: int
    XAdvance: int

_Value = Value

class Ligature:
    LigGlyph: str
    Component: list[str]
    CompCount: int

class SubTable:
    ExtensionLookupType: int
    ExtSubTable: SubTable
    Format: int
    Coverage: _Coverage
    # One for all glyphs in format 1, a list in format 2.
    Value: _Value | list[_Value]
    ValueCount: int
    PairSet: list[object]
    PairSetCount: int
    ClassDef1: ClassDef
    ClassDef2: ClassDef
    ligatures: dict[str, list[Ligature]]
    BaseCoverage: _Coverage
    BaseArray: _BaseArray
    LigatureArray: _LigatureArray
    EntryExitRecord: list[_EntryExitRecord]

_SubTable = SubTable

class Lookup:
    LookupType: int
    SubTable: list[_SubTable]

_Lookup = Lookup

class LookupList:
    Lookup: list[_Lookup]

_LookupList = LookupList

class Feature:
    FeatureParams: object
    LookupListIndex: list[int]

_Feature = Feature

class FeatureRecord:
    FeatureTag: str
    Feature: _Feature

_FeatureRecord = FeatureRecord

class FeatureList:
    FeatureRecord: list[_FeatureRecord]

_FeatureList = FeatureList

class LangSys:
    FeatureIndex: list[int]
    FeatureCount: int

_LangSys = LangSys

class LangSysRecord:
    LangSys: _LangSys

_LangSysRecord = LangSysRecord

class Script:
    DefaultLangSys: LangSys
    LangSysRecord: list[_LangSysRecord]

_Script = Script

class ScriptRecord:
    ScriptTag: str
    Script: _Script

_ScriptRecord = ScriptRecord

class ScriptList:
    ScriptRecord: list[_ScriptRecord]

_ScriptList = ScriptList

class Layout:
    FeatureList: _FeatureList
    LookupList: _LookupList
    ScriptList: _ScriptList

class LayoutTable:
    table: Layout

class GDEF:
    GlyphClassDef: ClassDef

class table_G_D_E_F_:
    table: GDEF
