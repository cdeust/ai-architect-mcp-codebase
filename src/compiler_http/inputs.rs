//! Validate supplied documents in refusal precedence: index, Angular header,
//! then Java declarations, before asking the graph for any candidate.
use super::{
    digest, indexed_blob, lower_hex, relative, route, scoped, span, AnalysisSeal, Angular,
    Expected, FileManifest, IndexEvidence, IndexMetadata, JavaRow, Refusal, Verb, MAX_FACT_BYTES,
    MAX_ROWS,
};
use std::collections::BTreeMap;

pub(super) type JavaRoutes = BTreeMap<(Verb, String), (String, JavaRow)>;

pub(super) fn validated_manifest(
    index: IndexEvidence<'_>,
    angular_bytes: &[u8],
    java_bytes: &[u8],
    expected: Expected<'_>,
) -> Result<FileManifest, Refusal> {
    if !relative(expected.frontend)
        || !relative(expected.backend)
        || expected.frontend == expected.backend
        || scoped(expected.frontend, expected.backend)
        || scoped(expected.backend, expected.frontend)
    {
        return Err(Refusal::OutsideScope);
    }
    let meta: IndexMetadata =
        serde_json::from_slice(index.metadata).map_err(|_| Refusal::StaleIndex)?;
    let seal: AnalysisSeal =
        serde_json::from_slice(index.analysis_seal).map_err(|_| Refusal::StaleIndex)?;
    if !lower_hex(expected.snapshot, 40)
        || meta.commit_sha != expected.snapshot
        || seal.manifest_sha256 != expected.manifest_sha256
        || digest(index.manifest) != expected.manifest_sha256
    {
        return Err(Refusal::StaleIndex);
    }
    if angular_bytes.len() > MAX_FACT_BYTES || java_bytes.len() > MAX_FACT_BYTES {
        return Err(Refusal::InvalidDocument);
    }
    if digest(angular_bytes) != expected.angular_facts_sha256
        || digest(java_bytes) != expected.spring_facts_sha256
    {
        return Err(Refusal::WrongInput);
    }
    let manifest: FileManifest =
        serde_json::from_slice(index.manifest).map_err(|_| Refusal::StaleIndex)?;
    if manifest.schema_version != crate::indexer::manifest::MANIFEST_SCHEMA_VERSION
        || manifest
            .scope
            .as_ref()
            .is_none_or(|scope| scope.language.is_some())
    {
        return Err(Refusal::StaleIndex);
    }
    Ok(manifest)
}

pub(super) fn read_angular(
    angular_bytes: &[u8],
    manifest: &FileManifest,
    expected: Expected<'_>,
) -> Result<Angular, Refusal> {
    let angular: Angular =
        serde_json::from_slice(angular_bytes).map_err(|_| Refusal::InvalidDocument)?;
    if angular.snapshot != expected.snapshot {
        return Err(Refusal::StaleIndex);
    }
    if angular.schema != "angular-declared-http-facts/v1"
        || !lower_hex(expected.profile_sha256, 64)
        || angular.profile_sha256 != expected.profile_sha256
        || angular.profile.authority != "declared_build_inputs_only"
        || angular.profile.plugin_execution
    {
        return Err(Refusal::WrongProfile);
    }
    if angular.rows.len() > MAX_ROWS {
        return Err(Refusal::InvalidDocument);
    }
    if !lower_hex(expected.http_declaration_sha256, 64)
        || !lower_hex(expected.spring_web_sha256, 64)
    {
        return Err(Refusal::WrongInput);
    }
    for blob in angular.profile.files.iter().chain(&angular.profile.plugins) {
        indexed_blob(manifest, &blob.file, &blob.sha256)?;
    }
    Ok(angular)
}

pub(super) fn read_java(
    java_bytes: &[u8],
    manifest: &FileManifest,
    expected: Expected<'_>,
) -> Result<JavaRoutes, Refusal> {
    let mut java_by_route = BTreeMap::new();
    for line in java_bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        if java_by_route.len() >= MAX_ROWS {
            return Err(Refusal::InvalidDocument);
        }
        let java: JavaRow = serde_json::from_slice(line).map_err(|_| Refusal::InvalidDocument)?;
        let file = validate_java_row(&java, manifest, expected)?;
        let key = (java.verb, java.path.clone());
        if java_by_route.insert(key, (file, java)).is_some() {
            return Err(Refusal::AmbiguousRoute);
        }
    }
    Ok(java_by_route)
}

fn validate_java_row(
    java: &JavaRow,
    manifest: &FileManifest,
    expected: Expected<'_>,
) -> Result<String, Refusal> {
    if java.snapshot != expected.snapshot {
        return Err(Refusal::StaleIndex);
    }
    if java.spring_web_sha256 != expected.spring_web_sha256
        || java.annotation != java.verb.annotation()
        || !route(&java.path)
        || !relative(&java.file)
        || java.start_line == 0
        || !(java.start_line..=java.end_line).contains(&java.mapping_line)
        || java
            .owner
            .split('.')
            .any(|part| part.is_empty() || part.contains(['/', ':', '#']))
        || java.method.is_empty()
        || java.method.contains(['/', ':', '#'])
    {
        return Err(Refusal::WrongInput);
    }
    let file = format!("{}/{}", expected.backend, java.file);
    let size = indexed_blob(manifest, &file, &java.file_sha256)?;
    span(java.utf8_start, java.utf8_end_exclusive, size)?;
    Ok(file)
}
