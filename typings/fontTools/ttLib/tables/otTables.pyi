from fontTools.ttLib.tables.otBase import ValueRecord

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

class PosLookupRecord:
    SequenceIndex: int
    LookupListIndex: int

_PosLookupRecord = PosLookupRecord

class ChainPosClassRule:
    Backtrack: list[int]
    BacktrackGlyphCount: int
    Input: list[int]
    InputGlyphCount: int
    LookAhead: list[int]
    LookAheadGlyphCount: int
    PosLookupRecord: list[_PosLookupRecord]
    PosCount: int

_ChainPosClassRule = ChainPosClassRule

class ChainPosClassSet:
    ChainPosClassRule: list[_ChainPosClassRule]
    ChainPosClassRuleCount: int

_ChainPosClassSet = ChainPosClassSet

class SubstLookupRecord:
    SequenceIndex: int
    LookupListIndex: int

_SubstLookupRecord = SubstLookupRecord

class ChainSubClassRule:
    Backtrack: list[int]
    BacktrackGlyphCount: int
    Input: list[int]
    InputGlyphCount: int
    LookAhead: list[int]
    LookAheadGlyphCount: int
    SubstLookupRecord: list[_SubstLookupRecord]
    SubstCount: int

_ChainSubClassRule = ChainSubClassRule

class ChainSubClassSet:
    ChainSubClassRule: list[_ChainSubClassRule]
    ChainSubClassRuleCount: int

_ChainSubClassSet = ChainSubClassSet

class PairValueRecord:
    SecondGlyph: str
    Value1: ValueRecord | None
    Value2: ValueRecord | None

_PairValueRecord = PairValueRecord

class PairSet:
    PairValueRecord: list[_PairValueRecord]

_PairSet = PairSet

class Class2Record:
    Value1: ValueRecord | None
    Value2: ValueRecord | None

_Class2Record = Class2Record

class Class1Record:
    Class2Record: list[_Class2Record]

_Class1Record = Class1Record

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
    PairSet: list[_PairSet]
    PairSetCount: int
    ClassDef1: ClassDef
    ClassDef2: ClassDef
    ligatures: dict[str, list[Ligature]]
    BaseCoverage: _Coverage
    BaseArray: _BaseArray
    LigatureArray: _LigatureArray
    EntryExitRecord: list[_EntryExitRecord]
    ChainPosClassSet: list[_ChainPosClassSet | None]
    ChainSubClassSet: list[_ChainSubClassSet | None]
    ValueFormat1: int
    ValueFormat2: int
    Class1Count: int
    Class2Count: int
    Class1Record: list[_Class1Record]

class PairPos(SubTable): ...

class ReverseChainSingleSubst(SubTable):
    BacktrackCoverage: list[_Coverage]
    BacktrackGlyphCount: int
    LookAheadCoverage: list[_Coverage]
    LookAheadGlyphCount: int
    Substitute: list[str]
    GlyphCount: int

class ExtensionSubst(SubTable): ...

class ChainContextPos(SubTable):
    BacktrackCoverage: list[_Coverage]
    BacktrackGlyphCount: int
    InputCoverage: list[_Coverage]
    InputGlyphCount: int
    LookAheadCoverage: list[_Coverage]
    LookAheadGlyphCount: int
    PosLookupRecord: list[_PosLookupRecord]
    PosCount: int

_SubTable = SubTable

class Lookup:
    LookupType: int
    LookupFlag: int
    SubTable: list[_SubTable]
    SubTableCount: int
    MarkFilteringSet: int

_Lookup = Lookup

class LookupList:
    Lookup: list[_Lookup]
    LookupCount: int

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
