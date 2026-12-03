//! Every tool an MCP client lists, in the order it lists them. A surface
//! looks a call up here by name and calls the tool it finds; a name not
//! here is no tool.

use super::accept::ACCEPT;
use super::apply::APPLY;
use super::brief::BRIEF;
use super::review::REVIEW;
use super::spec::Tool;
use super::status::STATUS;

/// Every tool, in the order a surface lists them.
pub(crate) static TOOLS: [&dyn Tool; 5] = [&BRIEF, &APPLY, &ACCEPT, &STATUS, &REVIEW];

/// The tool listed under `name`, if one is.
pub(crate) fn listed(name: &str) -> Option<&'static dyn Tool> {
    TOOLS.iter().copied().find(|tool| tool.name() == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_is_found_by_its_name_alone() {
        for tool in TOOLS {
            let found = listed(tool.name()).map(|found| found.name());
            assert_eq!(found, Some(tool.name()));
        }
        for gone in ["get_context", "get_decisions_for_file", "map", ""] {
            assert!(listed(gone).is_none(), "{gone}");
        }
    }
}
