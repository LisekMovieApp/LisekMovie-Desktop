//! UI icons (24x24, `currentColor`) extracted from the web panel's `Icon.svelte`.

use iced::widget::svg;

/// Every UI icon of the web panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    /// `alert`.
    Alert,
    /// `back`.
    Back,
    /// `bell`.
    Bell,
    /// `bell_off`.
    BellOff,
    /// `book`.
    Book,
    /// `bookmark`.
    Bookmark,
    /// `camera`.
    Camera,
    /// `check`.
    Check,
    /// `chevron_down`.
    ChevronDown,
    /// `chevron_left`.
    ChevronLeft,
    /// `chevron_right`.
    ChevronRight,
    /// `chevron_up`.
    ChevronUp,
    /// `close`.
    Close,
    /// `concert`.
    Concert,
    /// `download`.
    Download,
    /// `external`.
    External,
    /// `film`.
    Film,
    /// `forward`.
    Forward,
    /// `fullscreen`.
    Fullscreen,
    /// `fullscreen_exit`.
    FullscreenExit,
    /// `globe`.
    Globe,
    /// `headphones`.
    Headphones,
    /// `heart`.
    Heart,
    /// `heart_filled`.
    HeartFilled,
    /// `info`.
    Info,
    /// `key`.
    Key,
    /// `lock`.
    Lock,
    /// `logout`.
    Logout,
    /// `menu`.
    Menu,
    /// `moon`.
    Moon,
    /// `more`.
    More,
    /// `music`.
    Music,
    /// `muted`.
    Muted,
    /// `next`.
    Next,
    /// `pause`.
    Pause,
    /// `pip`.
    Pip,
    /// `play`.
    Play,
    /// `plus`.
    Plus,
    /// `previous`.
    Previous,
    /// `queue`.
    Queue,
    /// `redo`.
    Redo,
    /// `refresh`.
    Refresh,
    /// `repeat`.
    Repeat,
    /// `replay`.
    Replay,
    /// `rewind`.
    Rewind,
    /// `search`.
    Search,
    /// `settings`.
    Settings,
    /// `shield`.
    Shield,
    /// `shuffle`.
    Shuffle,
    /// `stack`.
    Stack,
    /// `star`.
    Star,
    /// `subtitles`.
    Subtitles,
    /// `trash`.
    Trash,
    /// `tune`.
    Tune,
    /// `tv`.
    Tv,
    /// `undo`.
    Undo,
    /// `user`.
    User,
    /// `users`.
    Users,
    /// `volume`.
    Volume,
    /// `volume_low`.
    VolumeLow,
}

impl Icon {
    /// The SVG source of the icon.
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Icon::Alert => include_bytes!("../../../assets/icons/ui/alert.svg"),
            Icon::Back => include_bytes!("../../../assets/icons/ui/back.svg"),
            Icon::Bell => include_bytes!("../../../assets/icons/ui/bell.svg"),
            Icon::BellOff => include_bytes!("../../../assets/icons/ui/bell_off.svg"),
            Icon::Book => include_bytes!("../../../assets/icons/ui/book.svg"),
            Icon::Bookmark => include_bytes!("../../../assets/icons/ui/bookmark.svg"),
            Icon::Camera => include_bytes!("../../../assets/icons/ui/camera.svg"),
            Icon::Check => include_bytes!("../../../assets/icons/ui/check.svg"),
            Icon::ChevronDown => include_bytes!("../../../assets/icons/ui/chevron_down.svg"),
            Icon::ChevronLeft => include_bytes!("../../../assets/icons/ui/chevron_left.svg"),
            Icon::ChevronRight => include_bytes!("../../../assets/icons/ui/chevron_right.svg"),
            Icon::ChevronUp => include_bytes!("../../../assets/icons/ui/chevron_up.svg"),
            Icon::Close => include_bytes!("../../../assets/icons/ui/close.svg"),
            Icon::Concert => include_bytes!("../../../assets/icons/ui/concert.svg"),
            Icon::Download => include_bytes!("../../../assets/icons/ui/download.svg"),
            Icon::External => include_bytes!("../../../assets/icons/ui/external.svg"),
            Icon::Film => include_bytes!("../../../assets/icons/ui/film.svg"),
            Icon::Forward => include_bytes!("../../../assets/icons/ui/forward.svg"),
            Icon::Fullscreen => include_bytes!("../../../assets/icons/ui/fullscreen.svg"),
            Icon::FullscreenExit => include_bytes!("../../../assets/icons/ui/fullscreen_exit.svg"),
            Icon::Globe => include_bytes!("../../../assets/icons/ui/globe.svg"),
            Icon::Headphones => include_bytes!("../../../assets/icons/ui/headphones.svg"),
            Icon::Heart => include_bytes!("../../../assets/icons/ui/heart.svg"),
            Icon::HeartFilled => include_bytes!("../../../assets/icons/ui/heart_filled.svg"),
            Icon::Info => include_bytes!("../../../assets/icons/ui/info.svg"),
            Icon::Key => include_bytes!("../../../assets/icons/ui/key.svg"),
            Icon::Lock => include_bytes!("../../../assets/icons/ui/lock.svg"),
            Icon::Logout => include_bytes!("../../../assets/icons/ui/logout.svg"),
            Icon::Menu => include_bytes!("../../../assets/icons/ui/menu.svg"),
            Icon::Moon => include_bytes!("../../../assets/icons/ui/moon.svg"),
            Icon::More => include_bytes!("../../../assets/icons/ui/more.svg"),
            Icon::Music => include_bytes!("../../../assets/icons/ui/music.svg"),
            Icon::Muted => include_bytes!("../../../assets/icons/ui/muted.svg"),
            Icon::Next => include_bytes!("../../../assets/icons/ui/next.svg"),
            Icon::Pause => include_bytes!("../../../assets/icons/ui/pause.svg"),
            Icon::Pip => include_bytes!("../../../assets/icons/ui/pip.svg"),
            Icon::Play => include_bytes!("../../../assets/icons/ui/play.svg"),
            Icon::Plus => include_bytes!("../../../assets/icons/ui/plus.svg"),
            Icon::Previous => include_bytes!("../../../assets/icons/ui/previous.svg"),
            Icon::Queue => include_bytes!("../../../assets/icons/ui/queue.svg"),
            Icon::Redo => include_bytes!("../../../assets/icons/ui/redo.svg"),
            Icon::Refresh => include_bytes!("../../../assets/icons/ui/refresh.svg"),
            Icon::Repeat => include_bytes!("../../../assets/icons/ui/repeat.svg"),
            Icon::Replay => include_bytes!("../../../assets/icons/ui/replay.svg"),
            Icon::Rewind => include_bytes!("../../../assets/icons/ui/rewind.svg"),
            Icon::Search => include_bytes!("../../../assets/icons/ui/search.svg"),
            Icon::Settings => include_bytes!("../../../assets/icons/ui/settings.svg"),
            Icon::Shield => include_bytes!("../../../assets/icons/ui/shield.svg"),
            Icon::Shuffle => include_bytes!("../../../assets/icons/ui/shuffle.svg"),
            Icon::Stack => include_bytes!("../../../assets/icons/ui/stack.svg"),
            Icon::Star => include_bytes!("../../../assets/icons/ui/star.svg"),
            Icon::Subtitles => include_bytes!("../../../assets/icons/ui/subtitles.svg"),
            Icon::Trash => include_bytes!("../../../assets/icons/ui/trash.svg"),
            Icon::Tune => include_bytes!("../../../assets/icons/ui/tune.svg"),
            Icon::Tv => include_bytes!("../../../assets/icons/ui/tv.svg"),
            Icon::Undo => include_bytes!("../../../assets/icons/ui/undo.svg"),
            Icon::User => include_bytes!("../../../assets/icons/ui/user.svg"),
            Icon::Users => include_bytes!("../../../assets/icons/ui/users.svg"),
            Icon::Volume => include_bytes!("../../../assets/icons/ui/volume.svg"),
            Icon::VolumeLow => include_bytes!("../../../assets/icons/ui/volume_low.svg"),
        }
    }

    /// An Iced SVG handle for the icon.
    pub fn handle(self) -> svg::Handle {
        svg::Handle::from_memory(self.bytes())
    }
}
