//! Plugin builds without output.
//!
//! The editor and the Piton tools need the diagnostics of the plugins, and
//! they have no terminal for a report.

use std::rc::Rc;
use std::sync::Arc;

use piton_compile::module::ParseCache;
use piton_compile::{Compilation, Project};
use piton_core::{Diagnostic, Span};

use crate::plan::PluginPlan;
use crate::{Services, Stream};

/// The services for a host that prints nothing and asks nothing, such as the
/// editor and Piton Chat.
pub struct Quiet {
    pub project: Project,
    /// The parses of the host. A plugin compiles the files on disk. Most of
    /// them have the text that the host parsed already.
    pub parses: Arc<ParseCache>,
}

impl Services for Quiet {
    fn project(&self) -> &Project {
        &self.project
    }
    fn write(&self, _: Stream, _: &str) {}
    fn paint(&self, _: &str, text: &str) -> String {
        text.to_string()
    }
    fn report(&self, _: &str, _: &str) {}
    fn diagnostic(&self, _: Diagnostic) {}
    fn compilation_diagnostics(&self, _: &Compilation) -> bool {
        false
    }
    fn compile(&self, workspace: bool) -> Option<Compilation> {
        let project = self.project.clone();
        Some(if workspace {
            Compilation::build_workspace_cached(project, Default::default(), &[], &self.parses, None)
        } else {
            Compilation::build_cached(project, &self.parses)
        })
    }
    fn slice(&self, _: &Compilation, _: &str, _: &dyn piton_emit::markdown::LinkResolver) -> u8 {
        1
    }
}

/// Plans each plugin build that the project enabled. When a plugin fails, or
/// makes a plan that is not correct, the configuration shows an error. The
/// other plugins continue to plan.
// piton: PluginBuild.planOnly
pub fn plan(project: &Project, parses: &Arc<ParseCache>) -> Vec<PluginPlan> {
    if project.config_path.is_none() {
        return Vec::new();
    }
    let (manifests, _) = crate::discover(project);
    let mut plans = Vec::new();
    for manifest in crate::builders(project, &manifests) {
        let services = Rc::new(Quiet { project: project.clone(), parses: parses.clone() });
        let failure = match crate::run_build(&manifests, &manifest.name, services) {
            Ok(planned) => match crate::plan::read(manifest, &planned, &project.root) {
                Ok(plan) => {
                    plans.push(plan);
                    continue;
                }
                Err(message) => message,
            },
            Err(failure) => failure.to_string(),
        };
        plans.push(PluginPlan {
            diagnostics: vec![Diagnostic::error(
                "plugin-failed",
                format!("plugin `{}` failed to plan its build: {failure}", manifest.name),
                project.config_path.clone().unwrap_or_default(),
                Span::default(),
            )],
            ..PluginPlan::default()
        });
    }
    plans
}
