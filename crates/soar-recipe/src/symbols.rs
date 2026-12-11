/// The categories of the freedesktop.org menu specification, main,
/// additional and reserved.
pub(crate) const CATEGORIES: &[&str] = &[
    "2DGraphics",
    "3DGraphics",
    "Accessibility",
    "ActionGame",
    "Adult",
    "AdventureGame",
    "Amusement",
    "Applet",
    "ArcadeGame",
    "Archiving",
    "Art",
    "ArtificialIntelligence",
    "Astronomy",
    "Audio",
    "AudioVideo",
    "AudioVideoEditing",
    "Biology",
    "BlocksGame",
    "BoardGame",
    "Building",
    "Calculator",
    "Calendar",
    "CardGame",
    "Chart",
    "Chat",
    "Chemistry",
    "Clock",
    "Compression",
    "ComputerScience",
    "ConsoleOnly",
    "Construction",
    "ContactManagement",
    "Core",
    "DDE",
    "DataVisualization",
    "Database",
    "Debugger",
    "DesktopSettings",
    "Development",
    "Dialup",
    "Dictionary",
    "DiscBurning",
    "Documentation",
    "Economy",
    "Education",
    "Electricity",
    "Electronics",
    "Email",
    "Emulator",
    "Engineering",
    "Feed",
    "FileManager",
    "FileTools",
    "FileTransfer",
    "Filesystem",
    "Finance",
    "FlowChart",
    "GNOME",
    "GTK",
    "GUIDesigner",
    "Game",
    "Geography",
    "Geology",
    "Geoscience",
    "Graphics",
    "HamRadio",
    "HardwareSettings",
    "History",
    "Humanities",
    "IDE",
    "IRCClient",
    "ImageProcessing",
    "InstantMessaging",
    "Java",
    "KDE",
    "KidsGame",
    "Languages",
    "Literature",
    "LogicGame",
    "Maps",
    "Math",
    "MedicalSoftware",
    "Midi",
    "Mixer",
    "Monitor",
    "Motif",
    "Music",
    "Network",
    "News",
    "NumericalAnalysis",
    "OCR",
    "Office",
    "P2P",
    "PDA",
    "PackageManager",
    "ParallelComputing",
    "Photography",
    "Physics",
    "Player",
    "Presentation",
    "Printing",
    "Profiling",
    "ProjectManagement",
    "Publishing",
    "Qt",
    "RasterGraphics",
    "Recorder",
    "RemoteAccess",
    "RevisionControl",
    "Robotics",
    "RolePlaying",
    "Scanning",
    "Science",
    "Screensaver",
    "Security",
    "Sequencer",
    "Settings",
    "Shell",
    "Shooter",
    "Simulation",
    "Spirituality",
    "Sports",
    "SportsGame",
    "Spreadsheet",
    "StrategyGame",
    "System",
    "TV",
    "Telephony",
    "TelephonyTools",
    "TerminalEmulator",
    "TextEditor",
    "TextTools",
    "Translation",
    "TrayIcon",
    "Tuner",
    "Utility",
    "VectorGraphics",
    "Video",
    "VideoConference",
    "Viewer",
    "WebBrowser",
    "WebDevelopment",
    "WordProcessor",
    "XFCE",
];

/// Accepts a package name: a lowercase letter or digit, then lowercase
/// letters, digits, `.`, `_`, `+` and `-`.
pub(crate) fn package(text: &str) -> Result<String, String> {
    let mut chars = text.chars();
    let first_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    let rest_ok = chars.all(|c| {
        c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '+' | '-')
    });
    if first_ok && rest_ok {
        Ok(text.to_owned())
    } else {
        Err(format!("`{text}` is not a package name"))
    }
}

/// Accepts an SPDX license expression of current identifiers, with
/// `LicenseRef-` for anything the list does not have.
pub(crate) fn license(text: &str) -> Result<String, String> {
    spdx::Expression::parse(text)
        .map(|_| text.to_owned())
        .map_err(|e| format!("`{text}` is not an SPDX expression: {}", e.reason))
}

/// Accepts any text, for a symbol type whose complete set of values
/// already decides what is valid.
pub(crate) fn listed(text: &str) -> Result<String, String> {
    Ok(text.to_owned())
}

#[cfg(test)]
#[path = "symbols_tests.rs"]
mod tests;
