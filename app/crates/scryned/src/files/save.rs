//! `file.save`: the save state machine of the protocol. Writers serialize on
//! the resolved native target; the check is a fresh observation that also
//! keeps the preimage; the target is checked again just before an atomic
//! publication in its own directory, and the result is read back.

use std::fs::File;
use std::io;

use scryne_protocol::methods::{FileSave, RecoveryPart, SaveEffect, SaveMode, Saved};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Disposition, Id};
use serde_json::Value;

use super::observe::{changed, same_bytes, version};
use super::uploads::Taken;
use super::{Files, Observed, Place, fs_error};
use crate::ops::{Control, Failure};
use crate::platform;
use crate::server::Shared;

fn to_value(saved: &Saved) -> Value {
    serde_json::to_value(saved).expect("results serialize")
}

fn outside() -> Failure {
    Failure::Error(RpcError::app(ErrorKind::Unsupported, "Link target is outside every registered root"))
}

fn entry_exists() -> Failure {
    Failure::Error(RpcError::app(ErrorKind::Conflict, "An entry exists at the target"))
}

/// A save's conflict: whether found by the check or the recheck, the
/// target changed before publication.
fn before_publication(error: RpcError) -> RpcError {
    RpcError { message: "Target changed before publication".into(), ..error }
}

fn stopped(control: &Control) -> Result<(), Failure> {
    control.stop().map_or(Ok(()), |stop| Err(Failure::Stopped(stop)))
}

/// Removes a staged file that will not be published.
struct Staged(Option<std::path::PathBuf>);

impl Drop for Staged {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl Files {
    /// The bytes a save submitted, retained for recovery before anything
    /// else; the upload's staging is then free.
    pub fn retain_submitted(&self, operation: &Id, upload: &Taken) -> Result<(), RpcError> {
        let kept = self.recovery.path(operation, RecoveryPart::Submitted);
        let moved = std::fs::rename(&upload.path, &kept);
        self.uploads.release(upload.length);
        moved.map_err(|error| fs_error(&error, "Retaining the submitted bytes"))
    }

    /// Runs a save that was admitted with `operation`. Blocking.
    pub fn save(
        &self,
        shared: &Shared,
        control: &Control,
        operation: &Id,
        params: &FileSave,
        upload: &Taken,
    ) -> Result<Value, Failure> {
        let place = self.place(shared, &params.target)?;
        match params.mode {
            SaveMode::Replace => self.replace(shared, control, operation, params, upload, &place),
            SaveMode::Create => self.create(shared, control, operation, upload, &place),
        }
    }

    fn observed_version(&self, place: &Place, observed: &Observed) -> scryne_protocol::types::FileVersion {
        let revision = self.mint(observed);
        version(&place.location, &revision, &observed.stamp, &observed.entry, observed.digest, &observed.sniff)
    }

    fn replace(
        &self,
        shared: &Shared,
        control: &Control,
        operation: &Id,
        params: &FileSave,
        upload: &Taken,
        place: &Place,
    ) -> Result<Value, Failure> {
        let target = match self.disk.resolve(&place.entry) {
            Ok(target) => target,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(Failure::Error(RpcError::app(ErrorKind::Conflict, "The file does not exist")));
            }
            Err(error) => return Err(Failure::Error(fs_error(&error, "The file"))),
        };
        if !Self::roots(shared).allows(&target) {
            return Err(outside());
        }
        let key = self.key(&target)?;
        let lock = self.lock(&key);
        let _writer = lock.lock().expect("writer lock");
        // Checking: a fresh observation, the preimage kept as it is read.
        let mut preimage = self
            .recovery
            .create(operation, RecoveryPart::Preimage)
            .map_err(|error| fs_error(&error, "Recovery storage"))?;
        let observed = self.observe(place, None, Some(&mut preimage), None)?;
        drop(preimage);
        let current = self.observed_version(place, &observed);
        if observed.key != key || Some(&current.revision) != params.expected_revision.as_ref() {
            self.recovery.discard(operation, RecoveryPart::Preimage);
            return Err(Failure::Error(before_publication(changed(Some(&current.revision)))));
        }
        stopped(control)?;
        let submitted = self.recovery.path(operation, RecoveryPart::Submitted);
        let preimage = self.recovery.path(operation, RecoveryPart::Preimage);
        if observed.digest == upload.sha256
            && observed.stamp.length == upload.length
            && same_bytes(&preimage, &submitted).map_err(|error| fs_error(&error, "Comparing the bytes"))?
        {
            return Ok(to_value(&Saved { version: current, effect: SaveEffect::Unchanged }));
        }
        // Staging, in the target's own directory, with its mode and owner.
        let like = std::fs::metadata(&target).map_err(|error| fs_error(&error, "The file"))?;
        let dir = target.parent().expect("a file has a parent");
        let mut source = File::open(&submitted).map_err(|error| fs_error(&error, "Recovery storage"))?;
        let staged =
            self.disk.stage(dir, &mut source, Some(&like)).map_err(|error| fs_error(&error, "Staging the save"))?;
        let mut staged = Staged(Some(staged));
        // The last check before publication: the same entry, the same
        // target, and the target as checked.
        let unchanged = || -> bool {
            let same_target = self.disk.resolve(&place.entry).ok().as_ref() == Some(&target);
            let same_entry = platform::entry_id(&place.entry).ok().as_deref() == Some(observed.entry.as_str());
            let same_file =
                File::open(&target).and_then(|file| platform::stamp(&file)).ok().as_ref() == Some(&observed.stamp);
            same_target && same_entry && same_file
        };
        if !unchanged() {
            return Err(Failure::Error(self.conflict_after_check(place)));
        }
        stopped(control)?;
        let path = staged.0.clone().expect("staged");
        self.disk
            .publish_replace(&path, &target)
            .map_err(|error| Failure::Error(fs_error(&error, "Publishing the save")))?;
        staged.0 = None;
        control.effects(Disposition::Committed);
        self.verify(place, upload, SaveEffect::Written)
    }

    fn create(
        &self,
        shared: &Shared,
        control: &Control,
        operation: &Id,
        upload: &Taken,
        place: &Place,
    ) -> Result<Value, Failure> {
        match std::fs::symlink_metadata(&place.entry) {
            Ok(_) => return Err(entry_exists()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(Failure::Error(fs_error(&error, "The target"))),
        }
        let parent = place.entry.parent().ok_or_else(|| RpcError::invalid_params("A root is not a file"))?;
        let dir = match self.disk.resolve(parent) {
            Ok(dir) if dir.is_dir() => dir,
            Ok(_) => return Err(Failure::Error(RpcError::app(ErrorKind::NotFound, "The parent is not a directory"))),
            Err(error) => return Err(Failure::Error(fs_error(&error, "The parent directory"))),
        };
        let target = dir.join(place.entry.file_name().expect("a file has a name"));
        if !Self::roots(shared).allows(&target) {
            return Err(outside());
        }
        let key = self.key(&target)?;
        let lock = self.lock(&key);
        let _writer = lock.lock().expect("writer lock");
        let submitted = self.recovery.path(operation, RecoveryPart::Submitted);
        let mut source = File::open(&submitted).map_err(|error| fs_error(&error, "Recovery storage"))?;
        let staged = self.disk.stage(&dir, &mut source, None).map_err(|error| fs_error(&error, "Staging the save"))?;
        let mut staged = Staged(Some(staged));
        stopped(control)?;
        let path = staged.0.clone().expect("staged");
        match self.disk.publish_create(&path, &target) {
            Ok(()) => staged.0 = None,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Err(entry_exists()),
            Err(error) => return Err(Failure::Error(fs_error(&error, "Publishing the save"))),
        }
        control.effects(Disposition::Committed);
        self.verify(place, upload, SaveEffect::Created)
    }

    /// The conflict for a target that changed after its check.
    fn conflict_after_check(&self, place: &Place) -> RpcError {
        let error = match self.observe(place, None, None, None) {
            Ok(observed) => changed(Some(&self.mint(&observed))),
            Err(_) => changed(None),
        };
        before_publication(error)
    }

    /// Reads the location back. Bytes other than the submitted ones mean
    /// another writer interfered: the outcome is unknown, never success.
    fn verify(&self, place: &Place, upload: &Taken, effect: SaveEffect) -> Result<Value, Failure> {
        match self.observe(place, None, None, None) {
            Ok(after) if after.digest == upload.sha256 && after.stamp.length == upload.length => {
                Ok(to_value(&Saved { version: self.observed_version(place, &after), effect }))
            }
            Ok(after) => {
                let revision = self.mint(&after);
                Err(Failure::Unknown(
                    RpcError::app(ErrorKind::UnknownOutcome, "The file changed during publication")
                        .with_details(serde_json::json!({"revision": revision})),
                ))
            }
            Err(error) => Err(Failure::Unknown(RpcError::app(
                ErrorKind::UnknownOutcome,
                format!("The saved file could not be read back: {}", error.message),
            ))),
        }
    }
}
