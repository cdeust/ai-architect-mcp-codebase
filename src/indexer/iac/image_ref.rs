//! The parts of a container image reference.

/// Splits a container image reference into (registry, name, tag).
/// `registry.io/team/app:1.2` → ("registry.io/team", "app", "1.2");
/// `nginx` → ("", "nginx", ""). A `@sha256:` digest is treated as the tag.
pub(super) fn split_image_ref(reference: &str) -> (String, String, String) {
    let (path, tag) = if let Some((p, t)) = reference.split_once('@') {
        (p, t.to_string())
    } else if let Some(idx) = reference.rfind(':') {
        // A ':' before a '/' is a registry port, not a tag — guard against it.
        if reference[idx..].contains('/') {
            (reference, String::new())
        } else {
            (&reference[..idx], reference[idx + 1..].to_string())
        }
    } else {
        (reference, String::new())
    };
    match path.rsplit_once('/') {
        Some((registry, name)) => (registry.to_string(), name.to_string(), tag),
        None => (String::new(), path.to_string(), tag),
    }
}

/// The bare image name (repo component, no registry/tag) used by the
/// image→Dockerfile directory heuristic.
pub(super) fn image_name(reference: &str) -> String {
    split_image_ref(reference).1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_image_refs() {
        assert_eq!(
            split_image_ref("registry.io/team/app:1.2"),
            ("registry.io/team".into(), "app".into(), "1.2".into())
        );
        assert_eq!(
            split_image_ref("nginx"),
            (String::new(), "nginx".into(), String::new())
        );
        assert_eq!(
            split_image_ref("localhost:5000/web"),
            ("localhost:5000".into(), "web".into(), String::new())
        );
        assert_eq!(image_name("registry.io/team/web:latest"), "web");
    }
}
