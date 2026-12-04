//! A retained input is trusted only after its bytes match the bound digest.
use super::super::native_checkpoint::NativeCheckpointPlan;
use super::{
    digest_exact_bounded, validate_retained_input_identity, NativeAcceptanceManifest,
    NativeProcessIdentity, NativeRetainedInput, NativeWindowProofError, NATIVE_WINDOW_STATE_SCHEMA,
};
use crate::automation::script::{parse_script, validate_script};
use std::path::Path;

pub(super) fn verify_retained_input(
    root: &Path,
    input: &NativeRetainedInput,
    maximum_byte_length: u64,
) -> Result<(), NativeWindowProofError> {
    validate_retained_input_identity(input, maximum_byte_length)?;
    let relative = Path::new(&input.relative_path);
    #[cfg(unix)]
    if relative.starts_with("inputs") {
        if let Some(shared) = super::super::native_artifacts::SharedInputs::open(root, 1024 * 1024)
            .map_err(|_| NativeWindowProofError::Receipt)?
        {
            if let Some(member) = shared.members.get(&input.relative_path) {
                if member.byte_length != input.byte_length || member.sha256 != input.sha256 {
                    return Err(NativeWindowProofError::Receipt);
                }
                return shared
                    .verify_member(root, &input.relative_path, maximum_byte_length)
                    .map_err(|_| NativeWindowProofError::Receipt);
            }
        }
    }
    #[cfg(unix)]
    let file = super::super::artifact::ArtifactDirectory::open(root)
        .and_then(|directory| directory.open_member(relative));
    #[cfg(not(unix))]
    let file = super::open_physical_relative_nofollow(root, relative, input.byte_length)
        .map(|(file, _)| file);
    let mut file = file.map_err(|_| NativeWindowProofError::Receipt)?;
    let metadata = file
        .metadata()
        .map_err(|_| NativeWindowProofError::Receipt)?;
    if !metadata.is_file()
        || metadata.len() != input.byte_length
        || digest_exact_bounded(&mut file, input.byte_length, maximum_byte_length)? != input.sha256
    {
        return Err(NativeWindowProofError::Receipt);
    }
    Ok(())
}

pub(super) fn verify_retained_executable(
    root: &Path,
    input: &NativeRetainedInput,
    process: &NativeProcessIdentity,
    limit: u64,
) -> Result<(), NativeWindowProofError> {
    verify_retained_input(root, input, limit)?;
    if input.sha256 != process.executable_sha256 {
        return Err(NativeWindowProofError::Receipt);
    }
    Ok(())
}

pub(super) fn validate_checkpoint_plan(
    source: &[u8],
    manifest: &NativeAcceptanceManifest,
) -> Result<(), NativeWindowProofError> {
    let path = &manifest.script.relative_path;
    let document = parse_script(source, path).map_err(|_| NativeWindowProofError::Receipt)?;
    let script = validate_script(document, path).map_err(|_| NativeWindowProofError::Receipt)?;
    let mut plan = NativeCheckpointPlan::derive(source, &script)
        .map_err(|_| NativeWindowProofError::Receipt)?;
    // Before explicit obligations, this script name selected the linked floors.
    // Replay that contract only for historical publication histories.
    if script.native_obligation.is_none()
        && manifest
            .publications
            .iter()
            .all(|publication| publication.state.schema == NATIVE_WINDOW_STATE_SCHEMA)
    {
        plan.linked_floors = script.name() == "linked-playable-v1";
    }
    if manifest.window.checkpoint_plan.as_ref() != Some(&plan) {
        return Err(NativeWindowProofError::Receipt);
    }
    Ok(())
}
