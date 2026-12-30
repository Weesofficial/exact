use super::*;

#[test]
fn all_four_beta_developer_hosts_parse_and_enforce_host_target_matrix() {
    for tag in [
        "x86_64-unknown-linux-gnu",
        "aarch64-unknown-linux-gnu",
        "aarch64-apple-darwin",
        "x86_64-pc-windows-msvc",
    ] {
        let host = Target::parse(tag).expect("known Beta developer host");
        // Web builds on all 4 hosts with zero platform SDK.
        assert_eq!(
            plan_host_target(host, ReleasePlatform::Web, HostEnvironment::default()).unwrap(),
            HostBuildMode::LocalNoPlatformSdk
        );
    }
    // Linux/Windows require remote iOS host for iOS builds.
    assert!(plan_host_target(
        Target::LinuxX64,
        ReleasePlatform::Ios,
        HostEnvironment::default()
    )
    .is_err());
    assert_eq!(
        plan_host_target(
            Target::WindowsX64,
            ReleasePlatform::Ios,
            HostEnvironment {
                has_remote_ios_host: true,
                ..Default::default()
            }
        )
        .unwrap(),
        HostBuildMode::RemotePrebuiltIosHost
    );
    assert_eq!(
        plan_host_target(
            Target::MacArm64,
            ReleasePlatform::Ios,
            HostEnvironment {
                has_xcode: true,
                ..Default::default()
            }
        )
        .unwrap(),
        HostBuildMode::LocalXcode
    );
}

#[test]
fn windows_builds_its_apps_on_both_processors() {
    for host in Target::ALL {
        let plan = plan_host_target(host, ReleasePlatform::Windows, HostEnvironment::default());
        let windows = [Target::WindowsX64, Target::WindowsArm64].contains(&host);
        assert_eq!(plan.is_ok(), windows, "{plan:?}");
        assert_eq!(Target::windows(host.tag()), windows);
        assert_eq!(Target::parse(host.tag()).unwrap(), host);
    }
}

#[test]
fn seeded_sixth_preview_profile_is_refused_and_store_profiles_forbid_native_ota() {
    assert_eq!(DistributionProfile::ALL.len(), 5);
    assert!(DistributionProfile::parse("preview").is_err());
    assert!(!DistributionProfile::AppStore.permits_native_code_ota());
    assert!(!DistributionProfile::Play.permits_native_code_ota());
    assert!(DistributionProfile::Direct.permits_native_code_ota());
}

#[test]
fn privacy_manifest_emits_only_declared_grant_api_categories() {
    let empty = generate_privacy_manifest(&[]);
    assert!(empty.contains("<key>NSPrivacyTracking</key>"));
    assert!(!empty.contains("NSPrivacyAccessedAPICategoryFileTimestamp"));

    let with_storage = generate_privacy_manifest(&["storage.collection", "secret.keep"]);
    assert!(with_storage.contains("NSPrivacyAccessedAPICategoryFileTimestamp"));
    assert!(with_storage.contains("NSPrivacyAccessedAPICategoryUserDefaults"));
}

#[test]
fn stability_inventory_covers_all_nine_1_0_surface_families_and_six_month_overlap() {
    assert_eq!(STABILITY_INVENTORY.len(), 9);
    assert_eq!(BETA_OS_SUPPORT_POLICY.prior_minor_overlap_months, 6);
    assert_eq!(
        BETA_OS_SUPPORT_POLICY.required_ga_platforms,
        &["web", "ios", "android", "macos"]
    );
}

#[test]
fn dev_stampable_ios_uses_local_stamp_on_linux_x64_and_mac_arm64_but_release_never_does() {
    let bare = HostEnvironment::default();
    for host in [Target::LinuxX64, Target::MacArm64] {
        assert_eq!(
            plan_ios_build_mode(host, false, true, bare).unwrap(),
            HostBuildMode::LocalStampPrebuiltHost
        );
        // Release builds NEVER stamp prebuilt dev hosts, even when stampable is true.
        assert!(plan_ios_build_mode(host, true, true, bare).is_err());
        // Non-stampable dev builds fall back to Xcode or remote host.
        assert!(plan_ios_build_mode(host, false, false, bare).is_err());
    }
    // macOS with Xcode builds --release via LocalXcode.
    assert_eq!(
        plan_ios_build_mode(
            Target::MacArm64,
            true,
            true,
            HostEnvironment {
                has_xcode: true,
                ..Default::default()
            }
        )
        .unwrap(),
        HostBuildMode::LocalXcode
    );
}
