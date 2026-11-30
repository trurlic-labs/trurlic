//! The `issues` section of `status`: the graph's validation issues, sorted;
//! `check` lists them, and the placement issues, as the same item.

use crate::store::{Issue, IssueKind};
use crate::tools::spec::output::{Str, Tag};
use crate::tools::spec::{Output, Shown};

pub(crate) struct IssueItem {
    kind: IssueKind,
    pub(crate) subject: String,
    pub(crate) message: String,
}

pub(in crate::tools) fn issue_item(issue: Issue) -> IssueItem {
    IssueItem {
        kind: issue.kind,
        subject: issue.subject,
        message: issue.message,
    }
}

impl Output for IssueItem {
    fn declare(fields: &mut Shown<'_, Self>) {
        let kind = Tag {
            all: &IssueKind::ALL,
            name: IssueKind::as_str,
        };
        fields.required("kind", "The issue's kind.", &kind, |item| &item.kind);
        let subject = "What it is about, the same however its message reads: a node's name, \
                       an edge as `from -> to (depends_on)`, a cycle's members by name, \
                       comma-separated, or the graph directory of a placement issue.";
        fields.required("subject", subject, &Str, |item| &item.subject);
        fields.required(
            "message",
            "The file at fault, then the fault.",
            &Str,
            |item| &item.message,
        );
    }
}
