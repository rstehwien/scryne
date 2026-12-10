//! `scry mkdir`, `mv`, `cp` and `rm`. Paths are native paths on the
//! daemon's host under a registered root, as for the other file commands.
//! Within one workspace the daemon does the work; `--to-connection` names a
//! destination in another workspace, and then `scry` carries the entries
//! (`transfer`). A source file's revision is observed here unless `--rev`
//! names it.

use std::path::Path;

use scryne_client::pending::{EntryCall, EntryDone, EntryOutcome};
use scryne_protocol::methods::{
    DeleteEffect, EntryKind, FileCopy, FileDelete, FileMkdir, FileRename, MkdirEffect, RenameEffect,
};
use scryne_protocol::rpc::ErrorKind;
use scryne_protocol::types::{Location, Name, Revision};

use crate::files::{display, kind_name};
use crate::profiles::PendingFile;
use crate::run::{Connected, Context, Error, Result, connect_to};
use crate::transfer::{self, End, Report, Request, Step, Stop, Watch, entry, is_folder, kind_of, outcome_error};

/// The deadline of a folder or delete change.
const DEADLINE_MS: u32 = 60_000;

/// The command line follows a transfer quietly and tells notices on
/// standard error.
struct Quiet;

impl Watch for Quiet {
    fn step(&mut self, _: &Step) -> bool {
        true
    }

    fn notice(&mut self, notice: String) {
        eprintln!("scry: {notice}");
    }
}

impl Connected {
    /// This connection as one end of an entry change or a transfer.
    pub(crate) fn end(&mut self) -> End<'_, PendingFile> {
        End { session: &mut self.session, workspace_id: &self.workspace_id, pending: &mut self.pending }
    }

    /// The longest a job may take on this daemon.
    fn job_deadline(&self) -> u32 {
        self.session.initialized().limits.job_deadline_max_ms
    }
}

fn revision(text: Option<&str>) -> Result<Option<Revision>> {
    text.map(|text| Revision::new(text).map_err(|_| Error::Usage(format!("{text} is not a revision")))).transpose()
}

/// The source's kind, which must be there.
async fn source_kind(connected: &mut Connected, source: &Location, path: &str) -> Result<EntryKind> {
    kind_of(&mut connected.session, source)
        .await?
        .ok_or_else(|| Error::Failed(format!("{path}: no such file or folder")))
}

/// The revision a source carries: the one the user named, or for a file a
/// fresh observation. A folder carries none.
async fn source_revision(
    connected: &mut Connected,
    source: &Location,
    kind: EntryKind,
    path: &str,
    named: Option<Revision>,
) -> Result<Option<Revision>> {
    match (kind, named) {
        (EntryKind::Directory, Some(_)) => {
            Err(Error::Usage(format!("{path} is a folder; --rev names a file's revision")))
        }
        (_, Some(named)) => Ok(Some(named)),
        (EntryKind::File, None) => Ok(Some(connected.stat_of(source).await?.revision)),
        (_, None) => Ok(None),
    }
}

/// `scry mkdir <path>`: the folder and any missing parents.
pub async fn mkdir(context: &Context, path: &str) -> Result<()> {
    let mut connected = connect_to(context).await?;
    let location = connected.location(path).await?;
    let call = EntryCall::Mkdir(FileMkdir {
        operation_id: scryned::server::new_id(),
        deadline_ms: DEADLINE_MS,
        location: location.clone(),
    });
    let outcome = entry(&mut connected.end(), &call, &mut Quiet).await?;
    connected.session.close().await;
    match outcome {
        EntryOutcome::Done(EntryDone::Made(made)) => {
            let effect = match made.effect {
                MkdirEffect::Created => "created",
                MkdirEffect::Unchanged => "unchanged",
            };
            println!("{}\t{effect}", display(&made.location));
            Ok(())
        }
        EntryOutcome::Conflict { kind: Some(kind), location, .. } => {
            let at = location.map_or_else(|| path.to_string(), |location| display(&location));
            Err(Error::Failed(format!("{path}: a {} is in the way at {at}", kind_name(kind))))
        }
        other => Err(outcome_error(other, path)),
    }
}

/// `scry rm <path>`: to Trash, or with `--permanent` deleted.
pub async fn rm(context: &Context, path: &str, rev: Option<&str>, permanent: bool) -> Result<()> {
    let named = revision(rev)?;
    let mut connected = connect_to(context).await?;
    let location = connected.location(path).await?;
    let kind = source_kind(&mut connected, &location, path).await?;
    let expected_revision = source_revision(&mut connected, &location, kind, path, named).await?;
    let call = EntryCall::Delete(FileDelete {
        operation_id: scryned::server::new_id(),
        deadline_ms: DEADLINE_MS,
        location,
        expected_revision,
        permanent: permanent.then_some(true),
    });
    let outcome = entry(&mut connected.end(), &call, &mut Quiet).await?;
    connected.session.close().await;
    match outcome {
        EntryOutcome::Done(EntryDone::Deleted(deleted)) => {
            let effect = match deleted.effect {
                DeleteEffect::Trashed => "trashed",
                DeleteEffect::Deleted => "deleted",
            };
            println!("{}\t{effect}", display(&deleted.location));
            Ok(())
        }
        EntryOutcome::Failed { error, partial: false }
            if error.kind() == Some(ErrorKind::Unsupported) && !permanent =>
        {
            Err(Error::Failed(format!("{}; `scry rm --permanent` deletes it permanently", error.message)))
        }
        other => Err(outcome_error(other, path)),
    }
}

/// What `scry mv` and `scry cp` are given.
pub struct Change<'a> {
    pub from: &'a str,
    pub to: &'a str,
    /// A connection profile whose workspace `to` is in.
    pub to_connection: Option<&'a str>,
    pub rev: Option<&'a str>,
    pub replace: bool,
}

/// A TO that ends in a separator names a folder that must exist.
fn names_a_folder(to: &str) -> bool {
    to.ends_with('/') || to.ends_with('\\')
}

/// The source's own name: its last segment, or a root's folder name.
fn own_name(source: &Location, native: &Path) -> Result<Name> {
    match source.segments.last() {
        Some(name) => Ok(name.clone()),
        None => native
            .file_name()
            .and_then(|name| name.to_str())
            .map(Name::utf8)
            .ok_or_else(|| Error::Usage(format!("{} has no name to keep", native.display()))),
    }
}

/// Whether `to` names the source itself spelled in another case: a
/// rename that changes only the spelling, never a move into itself.
fn same_but_case(source: &Location, to: &Location) -> bool {
    match (source.segments.split_last(), to.segments.split_last()) {
        (Some((a, a_parent)), Some((b, b_parent))) => {
            source.root_id == to.root_id
                && a_parent == b_parent
                && a.value != b.value
                && a.value.to_lowercase() == b.value.to_lowercase()
        }
        _ => false,
    }
}

/// Where the entry goes: into `to` when it is an existing folder, keeping
/// the source's name, else `to` itself; and the path the user knows it by.
async fn destination(
    connected: &mut Connected,
    source: &Location,
    source_native: &Path,
    change: &Change<'_>,
    moving: bool,
) -> Result<(Location, String)> {
    let to = connected.location(change.to).await?;
    let renaming_case = moving && same_but_case(source, &to);
    let into = !renaming_case && is_folder(&mut connected.session, &to).await?;
    if names_a_folder(change.to) && !into {
        return Err(Error::Failed(format!("{} is not an existing folder", change.to)));
    }
    if !into {
        return Ok((to, change.to.to_string()));
    }
    let name = own_name(source, source_native)?;
    let shown = Path::new(change.to).join(&name.value).display().to_string();
    let mut inside = to;
    inside.segments.push(name);
    Ok((inside, shown))
}

/// `scry mv <from> <to>`.
pub async fn mv(context: &Context, change: &Change<'_>) -> Result<()> {
    Box::pin(move_or_copy(context, change, true)).await
}

/// `scry cp <from> <to>`: a file, or a folder and what it holds.
pub async fn cp(context: &Context, change: &Change<'_>) -> Result<()> {
    Box::pin(move_or_copy(context, change, false)).await
}

async fn move_or_copy(context: &Context, change: &Change<'_>, moving: bool) -> Result<()> {
    let named = revision(change.rev)?;
    let mut source_end = connect_to(context).await?;
    let source = source_end.location(change.from).await?;
    let source_native = source_end.native_path(change.from)?;
    let kind = source_kind(&mut source_end, &source, change.from).await?;
    if kind == EntryKind::Directory && named.is_some() {
        return Err(Error::Usage(format!("{} is a folder; --rev names a file's revision", change.from)));
    }
    let other = match change.to_connection {
        None => None,
        Some(profile) => {
            let other = Context {
                client: context.client.clone(),
                daemon: context.daemon.clone(),
                profile: Some(profile.to_string()),
            };
            let other = connect_to(&other).await?;
            if other.workspace_id == source_end.workspace_id {
                other.session.close().await;
                None
            } else {
                Some(other)
            }
        }
    };
    let Some(mut destination_end) = other else {
        return within(source_end, change, moving, (source, source_native, kind), named).await;
    };
    let (to, shown) = destination(&mut destination_end, &source, &source_native, change, moving).await?;
    let request = Request { source, to, moving, replace: change.replace, revision: named };
    let temp = context.client.state.join("transfers").join(scryned::server::new_id().as_str());
    let result =
        transfer::transfer(&mut source_end.end(), &mut destination_end.end(), &request, &temp, &mut Quiet).await;
    source_end.session.close().await;
    destination_end.session.close().await;
    match result {
        Ok(report) => transferred(&report, &request),
        Err(Stop::Exists { kind, .. }) => {
            Err(Error::Failed(format!("{shown} exists ({}); --replace sends it to Trash first", kind_name(kind))))
        }
        Err(Stop::Interrupted { error, arrived }) => {
            for location in &arrived {
                println!("arrived\t{}", display(location));
            }
            Err(match error {
                Error::Failed(why) => {
                    Error::Failed(format!("{why}; the source is untouched, and {} of its files arrived", arrived.len()))
                }
                other => other,
            })
        }
    }
}

/// A finished transfer's lines: the destination, then each skipped entry.
/// A move that skipped any kept its source, which is a failure.
fn transferred(report: &Report, request: &Request) -> Result<()> {
    let done = if report.source_deleted { "moved" } else { "copied" };
    let replaced = if report.replaced { "\treplaced" } else { "" };
    println!("{}\t{done}{replaced}", display(&request.to));
    for skipped in &report.skipped {
        println!("skipped\t{}", display(skipped));
    }
    if request.moving && !report.source_deleted {
        return Err(Error::Failed(format!(
            "{} entries are neither files nor folders and were not sent, so the source was kept; the copy stays",
            report.skipped.len()
        )));
    }
    Ok(())
}

/// A move or copy within one workspace, which the daemon does.
async fn within(
    mut connected: Connected,
    change: &Change<'_>,
    moving: bool,
    (source, source_native, kind): (Location, std::path::PathBuf, EntryKind),
    named: Option<Revision>,
) -> Result<()> {
    let expected_revision = source_revision(&mut connected, &source, kind, change.from, named).await?;
    let (to, shown) = destination(&mut connected, &source, &source_native, change, moving).await?;
    let replace_revision = if change.replace && kind_of(&mut connected.session, &to).await? == Some(EntryKind::File) {
        Some(connected.stat_of(&to).await?.revision)
    } else {
        None
    };
    let (operation_id, deadline_ms, replace) =
        (scryned::server::new_id(), connected.job_deadline(), change.replace.then_some(true));
    let call = if moving {
        EntryCall::Rename(FileRename {
            operation_id,
            deadline_ms,
            location: source,
            to: to.clone(),
            expected_revision,
            replace,
            replace_revision,
        })
    } else {
        EntryCall::Copy(FileCopy {
            operation_id,
            deadline_ms,
            location: source,
            to: to.clone(),
            expected_revision,
            replace,
            replace_revision,
        })
    };
    let outcome = entry(&mut connected.end(), &call, &mut Quiet).await?;
    connected.session.close().await;
    match outcome {
        EntryOutcome::Done(EntryDone::Renamed(renamed)) => {
            let effect = match renamed.effect {
                RenameEffect::Renamed => "renamed",
                RenameEffect::Unchanged => "unchanged",
            };
            let replaced = if renamed.replaced { "\treplaced" } else { "" };
            println!("{}\t{effect}{replaced}", display(&renamed.location));
            Ok(())
        }
        EntryOutcome::Done(EntryDone::Copied(copied)) => {
            let replaced = if copied.replaced { "\treplaced" } else { "" };
            println!("{}\tcopied{replaced}", display(&copied.location));
            for skipped in &copied.skipped {
                println!("skipped\t{}", display(skipped));
            }
            Ok(())
        }
        EntryOutcome::Conflict { kind: Some(kind), location: Some(location), .. } if location == to => {
            Err(Error::Failed(format!("{shown} exists ({}); --replace sends it to Trash first", kind_name(kind))))
        }
        other => Err(outcome_error(other, change.from)),
    }
}

#[cfg(test)]
mod tests {
    use scryne_protocol::types::Id;

    use super::*;

    fn location(names: &[&str]) -> Location {
        Location {
            workspace_id: Id::new("w").unwrap(),
            root_id: Id::new("r").unwrap(),
            segments: names.iter().map(|name| Name::utf8(*name)).collect(),
        }
    }

    #[test]
    fn a_trailing_separator_names_a_folder() {
        assert!(names_a_folder("/w/dest/"));
        assert!(names_a_folder(r"C:\w\dest\"));
        assert!(!names_a_folder("/w/dest"));
    }

    #[test]
    fn only_another_spelling_in_the_same_folder_is_a_case_rename() {
        assert!(same_but_case(&location(&["sub", "Notes"]), &location(&["sub", "notes"])));
        assert!(!same_but_case(&location(&["sub", "notes"]), &location(&["sub", "notes"])));
        assert!(!same_but_case(&location(&["sub", "Notes"]), &location(&["other", "notes"])));
        assert!(!same_but_case(&location(&["notes"]), &location(&[])));
    }

    #[test]
    fn a_root_keeps_its_folder_name() {
        let name = own_name(&location(&[]), Path::new("/w/project")).unwrap();
        assert_eq!(name, Name::utf8("project"));
        assert_eq!(own_name(&location(&["a", "b.txt"]), Path::new("/ignored")).unwrap(), Name::utf8("b.txt"));
    }
}
