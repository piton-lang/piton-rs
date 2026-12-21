//! Plugin builds, as the editor sees them.
//!
//! The editor plans the build of a plugin when the user saves a file. It never
//! plans a build while the user types. Thus a keystroke does not run plugin code.
//! The editor keeps the plans until the next save. The editor shows their
//! diagnostics next to the compiler diagnostics. The editor preview and the source map
//! show the files that the plans will write.

use std::rc::Rc;
use std::sync::Arc;

use piton_compile::module::ParseCache;
use piton_compile::Project;

pub use piton_plugin::quiet::plan;
use piton_plugin::quiet::Quiet;

/// The anchors that the plugins of the project use, by file and name. An
/// example is the tests that the test plugin runs. They are roots of the
/// unused check, together with the entry. The editor asks for them when the
/// user saves a file, as for the build plans. When a plugin cannot supply
/// them, the result does not include that plugin. The other plugins still
/// count.
// piton: Lsp.features.unusedSymbolDetection
pub fn reached(project: &Project, parses: &Arc<ParseCache>) -> Vec<(std::path::PathBuf, String)> {
    if project.config_path.is_none() {
        return Vec::new();
    }
    let (manifests, _) = piton_plugin::discover(project);
    let (roots, _) = piton_plugin::reach::roots(project, &manifests, || Rc::new(Quiet { project: project.clone(), parses: parses.clone() }));
    roots.into_iter().map(|root| (root.file, root.name)).collect()
}

/// The findings of the inspect hooks of the project. An example is a
/// `frameworks` key that the migrate plugin moves to `plugins`. The editor
/// asks for them when the user saves a file, as for the build plans. The
/// editor offers the edits of each finding as a code action. It never applies
/// them without the user. A plugin that fails gives no findings.
pub fn findings(project: &Project, parses: &Arc<ParseCache>) -> Vec<piton_plugin::inspection::Finding> {
    if project.config_path.is_none() {
        return Vec::new();
    }
    let (manifests, _) = piton_plugin::discover(project);
    let mut found = Vec::new();
    for manifest in manifests.iter().filter(|manifest| manifest.inspect) {
        let services = Rc::new(Quiet { project: project.clone(), parses: parses.clone() });
        let Ok(result) = piton_plugin::run_inspect(&manifests, &manifest.name, services) else {
            continue;
        };
        if let Ok(findings) = piton_plugin::inspection::read(manifest, &result, &project.root) {
            found.extend(findings.into_iter().filter(|finding| !finding.edits.is_empty()));
        }
    }
    found
}

/// Makes the module hooks of the plugins of the project give the modules of
/// files that are not Piton. An example is an `.emul` file. A hook runs when the
/// compiler first loads such a file, and again only when its text changes.
pub fn install_modules(project: &Project) {
    let (manifests, _) = piton_plugin::discover(project);
    piton_plugin::modules::install(project, &manifests);
}
