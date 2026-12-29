//! What the screens show and change. Storage and hardware are on the other side
//! of [`Data`]; the interface only gets and sets values by key.

/// No list is longer than this.
const MOST_ENTRIES: i64 = 100_000;

/// A value of a key. Text is borrowed, so reading costs no allocation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Value<'a> {
    #[default]
    None,
    Bool(bool),
    Int(i64),
    Text(&'a str),
}

impl<'a> Value<'a> {
    pub fn on(self) -> bool {
        self == Value::Bool(true)
    }

    pub fn int(self) -> i64 {
        match self {
            Value::Int(n) => n,
            _ => 0,
        }
    }

    /// The number of entries of a list; an absurd one is cut short.
    pub fn count(self) -> usize {
        self.int().clamp(0, MOST_ENTRIES) as usize
    }

    pub fn text(self) -> &'a str {
        match self {
            Value::Text(t) => t,
            _ => "",
        }
    }
}

/// Keys that end in an index belong to lists; their length is the `…Count` key.
/// "Choice" keys hold the number of the chosen entry, from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// How far the app's update is, [`UpdateState`]'s number; none where the
    /// app cannot update itself, and About then shows the version alone.
    UpdateState,
    /// The version on offer, such as "0.2", and its size, such as "6.4 MB".
    UpdateVersion,
    UpdateSize,
    /// What is new in it, in a line.
    UpdateNews,
    /// Percent of the download.
    UpdateProgress,
    /// Why the download failed, such as "the connection was lost".
    UpdateError,
    /// Use the fonts a publisher put in a book.
    BookFonts,
    /// The font for books that bring none, as the row shows it, such as
    /// "Default · Mutala".
    Font(Language),
    /// How many choices the font list of a language has, the default first.
    FontCount(Language),
    FontName(Language, usize),
    /// Choice.
    FontChosen(Language),
    /// The text of [`credits::get`](crate::credits::get)'s entry, asked for only
    /// while its page is open.
    LicenceText(usize),
    // The status line at the top, the panel and About.
    /// "10:42", already in the wanted clock style.
    Clock,
    /// "Friday, 25 June".
    Date,
    /// Per cent.
    Battery,
    Charging,
    WifiOn,
    WifiConnecting,
    /// Joined to a network that leads nowhere.
    WifiNoInternet,
    /// 1 to 3 when connected, 0 when not.
    WifiBars,
    /// The last try to turn Wi-Fi on did not work.
    WifiFailed,
    NightMode,
    Ssh,
    /// SSH is starting or stopping.
    SshBusy,
    SshFailed,
    /// 0 to `LightMax`.
    Light,
    LightMax,
    /// 0 to `WarmthMax`; none on a device without a warm light, and then the
    /// panel shows no such row.
    Warmth,
    WarmthMax,
    NoticeCount,
    NoticeText(usize),
    /// 0 information, 1 low battery, 2 books.
    NoticeKind(usize),
    /// A short text of what is happening, or none.
    Busy,
    /// A line at the bottom of the screen, or none.
    Message,

    // Wi-Fi.
    NetworkCount,
    NetworkName(usize),
    NetworkBars(usize),
    /// "Connected", "Saved", "Locked".
    NetworkState(usize),
    NetworkConnected(usize),
    WifiOffAfterUse,
    WifiStopSearching,
    /// What happened last, in a line over the list, or none.
    NetworkNote,
    /// A network that asks for a password and is not saved.
    NetworkLocked(usize),
    NetworkScanning,
    /// What is wrong with what was typed, under the field, or none.
    EntryNote,
    /// What the list cannot show, in small under it, or none.
    NetworkHint,

    // SSH.
    SshPort,
    SshKeys,
    SshStopOnExit,
    /// Where to connect to while the server runs, or none.
    SshAddress,
    /// Where the allowed keys are read from.
    SshKeysNote,
    /// Why it cannot be turned on, or what went wrong, or none.
    SshNote,
    /// The switch cannot be tapped.
    SshBlocked,

    // Display.
    /// Choice: every page, every 12, chapter only.
    /// Choice: 0 clean, 1 faster.
    ScreenRefresh,
    RefreshEvery,
    RefreshAtChapter,
    Clock24Hours,
    RefreshPictures,
    EdgeSwipeLight,

    // Reading defaults and the reading status line.
    EnglishAppearance,
    BanglaAppearance,
    UrduAppearance,
    OwnAppearance,
    CloseButton,
    HighlightMenu,
    HighlightStyle,
    Hyphenation,
    /// How heavy the letters are, `Int` 0 to 4 for the steps 1 to 5.
    Boldness,
    /// `Int` 0 justified, 1 left.
    Alignment,
    ShowClock,
    ShowRead,
    ShowChapterLeft,
    ShowBookLeft,
    /// Notes at the end are left out of what is read and left.
    LeaveOutNotes,
    ShowProgressBar,
    ShowLowBattery,
    ReadPercent,
    /// "6m".
    ChapterLeft,
    /// "5h".
    BookLeft,

    // Dictionaries and gestures.
    DictionaryCount,
    DictionaryName(usize),
    DictionaryNote(usize),
    DictionaryOn(usize),
    BaseForm,
    /// Whether the word card has a Wikipedia tab.
    Wikipedia,
    /// In the order of [`crate::screens::GESTURES`].
    Gesture(usize),

    // Sleep and battery.
    /// Choice, in the order of [`crate::screens::SLEEP_SCREENS`].
    SleepScreen,
    /// Choice: 5, 10, 30 minutes, never.
    /// `Int` 0 off, 1 minutes, 2 pages.
    DailyGoal,
    /// How many can be chosen for that goal, and each of them.
    GoalChoices,
    GoalChoice(usize),
    /// `Int`, which one is chosen.
    GoalAmount,
    SleepAfter,
    /// Choice: 20, 30, 40 per cent, always.
    BatteryShownBelow,
    WarnAtLow,
    SleepOnCover,
    /// Choice: one picture, change each time.
    PictureMode,
    /// The chosen picture's name, and that of its folder.
    PictureName,
    PictureFolder,
    StatsOnPicture,
    WholePicture,

    // Time and About.
    SyncClock,
    TimeZone,
    Version,
    StartedWith,
    /// The app cannot start itself again: leaving does not offer it.
    NoRestart,
    /// The app has a page of measured figures, linked from About.
    HasTestPage,
    Device,
    /// A word under "Device", as for a model that was never tried; or empty.
    ModelNote,
    Firmware,
    SerialNumber,
    WifiAddress,
    Screen,
    StorageFree,
    Books,

    // Book sources.
    BookSourceCount,
    BookSourceName(usize),
    BookSourceNote(usize),
    /// The name of the book source being browsed.
    BookSourceTitle,
    ResultCount,
    ResultTitle(usize),
    ResultNote(usize),
    /// 0 not fetched, 1 saved, 2 downloading, 3 waiting, 4 failed.
    ResultState(usize),
    /// Per cent of a download.
    ResultProgress(usize),

    /// What has been typed into the text field.
    Entry,
    /// The network whose password is asked for, as the page's title.
    PasswordFor,
    /// The name of the keyboard's action key, if not the usual one.
    ActionName,
    /// The keyboard language last used: 0 English, 1 Bangla, 2 Urdu.
    KeyboardLanguage,
    /// Whether a language takes part; on unless set off.
    KeyboardLanguageOn(usize),

    // The library and its folder.
    /// The books folder's name.
    BooksFolder,
    /// Choice: 0 nothing runs, 1 updating, 2 rebuilding.
    Scanning,
    ScanDone,
    ScanTotal,
    /// "216 books · updated today".
    LibraryNote,
    /// Choice: 0 a grid of covers, 1 a list.
    LibraryView,
    SeriesNumber,
    CoverShadow,
    ListDescription,
    /// The Kindle shows its own sleep screen, so none can be chosen.
    SystemSleepScreen,
    FailedCount,
    FailedName(usize),
    /// The folder shown in the picker.
    FolderPath,
    FolderMissing,
    FolderHasParent,
    SubfolderCount,
    SubfolderName(usize),
    /// The number of books in it, or none if not known.
    SubfolderBooks(usize),

    /// What the library's search found for `Entry`.
    FoundCount,
    FoundTitle(usize),
    FoundNote(usize),
    /// What was searched for before, the newest first; none at the end.
    PastSearch(usize),
}

/// A grey picture the app may have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    /// A sample line in the font numbered `.1` of those that can write `.0`,
    /// drawn by the app, which loads that font only for this.
    FontSample(Language, usize),
    /// The cover of a book source's result.
    Cover(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    English,
    Bangla,
    Urdu,
}

/// Why text is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Search,
    BookSourceSearch,
    /// In the open book.
    BookSearch,
    Password,
    NetworkName,
    BookSourceAddress,
    /// A note on a highlight, of several lines.
    Note,
}

/// The values of [`Key::UpdateState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateState {
    Idle,
    Checking,
    Newest,
    Available,
    Downloading,
    Ready,
    Failed,
    NoInternet,
    LowBattery,
    DidNotStart,
}

/// What the app has to do; the interface cannot do it itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Exit,
    /// Leave the note as it was.
    NoteCancel,
    Restart,
    Sleep,
    /// Close the book and let the computer have the storage.
    AllowUsb,
    SetTimeNow,
    ChangeTimeZone,
    OpenNetwork(usize),
    ScanNetworks,
    ForgetNetwork,
    OpenBookSource(usize),
    AddBookSource,
    Download(usize),
    ReadingFont(Language),
    ChangeHighlightStyle,
    ClearNotice(usize),
    ClearNotices,
    CheckUpdate,
    DownloadUpdate,
    CancelUpdate,
    /// Restart to install the update.
    RestartNow,
    /// Install it at some later start.
    UpdateLater,
    Highlights,
    Statistics,
    /// The host's page of measured figures, from About.
    TestPage,
    /// A book the search found.
    OpenFound(usize),
    /// Search again for [`Key::PastSearch`] of this number.
    SearchPast(usize),
    ForgetSearches,
    /// Fill the folder keys and open [`Page::FolderPicker`](crate::screens::Page).
    ChooseFolder,
    /// Open the chooser of sleep pictures.
    ChoosePicture,
    OpenFolder(usize),
    FolderUp,
    UseFolder,
    UpdateLibrary,
    RebuildLibrary,
    CancelScan,
    /// The keyboard's enter key; the text is in [`Key::Entry`].
    Entered(Purpose),
}

/// A list whose rows are asked for only near what is on the screen. After a
/// render, [`Ui::wanted`](crate::ui::Ui::wanted) says which rows those are; the
/// app may forget the others. A row the app does not have yet is given as
/// [`Value::None`] and shown as "…".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Found,
    Results,
    Failed,
    Folders,
    Notices,
}

/// For drawing nodes that need nothing from the app.
impl Data for () {
    fn get(&self, _: Key) -> Value<'_> {
        Value::None
    }

    fn set(&mut self, _: Key, _: Value<'_>) {}
}

/// A part of a page that the app may leave out while it does nothing yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    /// A row of the Settings page, or anything else that leads to this page;
    /// for SSH and USB also their buttons on the quick panel.
    Group(crate::screens::ScreenId),
    /// A row or segments of a settings page that show or change this.
    Setting(Key),
    /// A row that asks the app for this.
    Action(Action),
    /// The row of this gesture, by its number in `GESTURES`.
    Gesture(usize),
}

pub trait Data {
    /// Whether to show a part of a page. What is left out leaves no gap.
    fn shows(&self, _what: Shows) -> bool {
        true
    }

    fn get(&self, key: Key) -> Value<'_>;
    fn set(&mut self, key: Key, value: Value<'_>);

    /// Exactly `width` × `height` grey bytes, if there are any.
    fn picture(&self, _which: Picture, _width: usize, _height: usize) -> Option<&[u8]> {
        None
    }
}
