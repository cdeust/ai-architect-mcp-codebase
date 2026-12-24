//! Which file is infrastructure as code, by its name.

use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum IacKind {
    Dockerfile,
    Kustomization,
    MaybeManifest,
    Other,
}

/// True for a file this pass may parse (a Dockerfile, a Kustomization, a
/// YAML manifest candidate), whatever its content turns out to be.
pub(in crate::indexer) fn is_iac_candidate(path: &Path) -> bool {
    classify(path) != IacKind::Other
}

/// Classifies a file by name (and, for `.yaml`/`.yml`, by a cheap content
/// sniff deferred to the parse step). source: pass_infrascan.c cbm_is_dockerfile
/// + pass_k8s.c file dispatch.
pub(super) fn classify(path: &Path) -> IacKind {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if name == "dockerfile" || name.starts_with("dockerfile.") || name.ends_with(".dockerfile") {
        return IacKind::Dockerfile;
    }
    if name == "kustomization.yaml" || name == "kustomization.yml" || name == "kustomization" {
        return IacKind::Kustomization;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "yaml" || ext == "yml" {
        return IacKind::MaybeManifest;
    }
    IacKind::Other
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_recognizes_every_naming_variant() {
        use std::path::PathBuf;
        let c = |p: &str| classify(&PathBuf::from(p));
        // Dockerfile: bare, `Dockerfile.<tag>` prefix, and `<name>.dockerfile`
        // suffix — each of the three alternatives, case-insensitive.
        assert_eq!(c("services/Dockerfile"), IacKind::Dockerfile);
        assert_eq!(c("services/Dockerfile.prod"), IacKind::Dockerfile);
        assert_eq!(c("services/web.dockerfile"), IacKind::Dockerfile);
        // Kustomization: .yaml, .yml, and extension-less.
        assert_eq!(c("base/kustomization.yaml"), IacKind::Kustomization);
        assert_eq!(c("base/kustomization.yml"), IacKind::Kustomization);
        assert_eq!(c("base/Kustomization"), IacKind::Kustomization);
        // Generic manifest candidates: BOTH .yaml and .yml.
        assert_eq!(c("k8s/deploy.yaml"), IacKind::MaybeManifest);
        assert_eq!(c("k8s/deploy.yml"), IacKind::MaybeManifest);
        // Non-IaC files are ignored.
        assert_eq!(c("src/main.rs"), IacKind::Other);
        assert_eq!(c("README.md"), IacKind::Other);
    }
}
