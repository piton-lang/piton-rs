//! The state of the screens of the menu: management, tests, build, import,
//! the specification lists and the settings window.

#[derive(Default)]
pub struct Screens {
    pub manage: super::manage::Manage,
    pub tests: super::testing::Tests,
    pub build: super::build::Build,
    /// The coverage of the import, as the last read gave it.
    pub import_coverage: Option<String>,
    /// The errors or the unused parts of the list that is open.
    pub spec_findings: Vec<super::spec::Finding>,
    /// The settings window changed the file, and the session has the older
    /// values.
    pub settings_changed: bool,
}
