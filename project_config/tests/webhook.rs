use hmac::Mac as _;

const ELO_CONFIG: &str = include_str!("../../examples/elo-garimpo.toml");
const SAMPLE_SHA: &str = "0123456789abcdef0123456789abcdef01234567";
const ZERO_SHA: &str = "0000000000000000000000000000000000000000";
const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

const fn nonzero(value: u64) -> std::num::NonZeroU64 {
    match std::num::NonZeroU64::new(value) {
        Some(non_zero) => non_zero,
        None => unreachable!(),
    }
}

fn sign_payload(secret: &[u8], payload: &[u8]) -> String {
    let mut mac = <hmac::Hmac<sha2::Sha256> as hmac::KeyInit>::new_from_slice(secret)
        .unwrap_or_else(|_| unreachable!("HMAC takes a key of any length"));
    mac.update(payload);
    let digest = mac.finalize().into_bytes();
    let mut header = String::from("sha256=");
    for byte in digest {
        header.push(char::from(HEX_DIGITS[usize::from(byte >> 4)]));
        header.push(char::from(HEX_DIGITS[usize::from(byte & 0x0f)]));
    }
    header
}

fn config_with_triggers(
    repo_url: &str,
    default_branch: &str,
    on_push: bool,
    on_pull_request: bool,
    branches: &[&str],
) -> Result<project_config::ProjectConfig, project_config::ParseError> {
    let branch_items: Vec<String> = branches.iter().map(|branch| format!("{branch:?}")).collect();
    let input = format!(
        "[project]\n\
         slug = \"sample\"\n\
         repo_url = {repo_url:?}\n\
         default_branch = {default_branch:?}\n\
         \n\
         [triggers]\n\
         on_push = {on_push}\n\
         on_pull_request = {on_pull_request}\n\
         branches = [{}]\n\
         \n\
         [[fuzz_targets]]\n\
         name = \"parser\"\n\
         image = \"ghcr.io/lorenzolfm/sample:main\"\n\
         binary = \"/targets/parser\"\n\
         default_duration_seconds = 300\n\
         cpu_millicores = 1000\n\
         memory_mib = 512\n",
        branch_items.join(", "),
    );
    project_config::parse(&input)
}

fn push_json(
    git_ref: &str,
    after: &str,
    deleted: bool,
    html_url: &str,
    clone_url: &str,
) -> Vec<u8> {
    format!(
        "{{\
         \"ref\":{git_ref:?},\
         \"after\":{after:?},\
         \"deleted\":{deleted},\
         \"pusher\":{{\"name\":\"octocat\"}},\
         \"repository\":{{\"html_url\":{html_url:?},\"clone_url\":{clone_url:?}}}\
         }}"
    )
    .into_bytes()
}

fn pull_request_json(
    action: &str,
    number: u64,
    draft: bool,
    base_ref: &str,
    head_sha: &str,
    html_url: &str,
) -> Vec<u8> {
    format!(
        "{{\
         \"action\":{action:?},\
         \"number\":{number},\
         \"pull_request\":{{\
           \"number\":{number},\
           \"draft\":{draft},\
           \"head\":{{\"sha\":{head_sha:?},\"ref\":\"feature\"}},\
           \"base\":{{\"ref\":{base_ref:?}}}\
         }},\
         \"repository\":{{\"html_url\":{html_url:?}}}\
         }}"
    )
    .into_bytes()
}

#[test]
fn verifies_official_github_hmac_sha256_test_vector() {
    let secret = b"It's a Secret to Everybody";
    let payload = b"Hello, World!";
    let expected = "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17";

    assert_eq!(sign_payload(secret, payload), expected);
    assert_eq!(
        project_config::verify_github_signature(secret, payload, expected),
        project_config::SignatureCheck::Valid,
    );
}

#[test]
fn rejects_empty_secret_malformed_headers_and_tampered_payloads() {
    let secret =
        b"webhook-secret-with-more-than-sixty-four-bytes-to-exercise-hmac-key-hashing-path";
    let payload = br#"{"zen":"Design for failure."}"#;
    let valid_header = sign_payload(secret, payload);

    assert_eq!(
        project_config::verify_github_signature(secret, payload, &valid_header),
        project_config::SignatureCheck::Valid,
    );
    assert_eq!(
        project_config::verify_github_signature(secret, b"", &sign_payload(secret, b"")),
        project_config::SignatureCheck::Valid,
    );

    assert_eq!(
        project_config::verify_github_signature(b"", payload, &valid_header),
        project_config::SignatureCheck::EmptySecret,
    );
    assert_eq!(
        project_config::verify_github_signature(b"", payload, ""),
        project_config::SignatureCheck::EmptySecret,
    );

    let mut tampered_payload = payload.to_vec();
    tampered_payload[0] ^= 0x01;
    assert_eq!(
        project_config::verify_github_signature(secret, &tampered_payload, &valid_header),
        project_config::SignatureCheck::InvalidSignature,
    );
    assert_eq!(
        project_config::verify_github_signature(b"wrong-secret", payload, &valid_header),
        project_config::SignatureCheck::InvalidSignature,
    );

    let mut flipped_header = valid_header.clone().into_bytes();
    let last_index = flipped_header.len() - 1;
    flipped_header[last_index] = if flipped_header[last_index] == b'0' { b'1' } else { b'0' };
    let flipped_header = String::from_utf8(flipped_header).unwrap();
    assert_eq!(
        project_config::verify_github_signature(secret, payload, &flipped_header),
        project_config::SignatureCheck::InvalidSignature,
    );

    let uppercase_header =
        format!("sha256={}", valid_header["sha256=".len()..].to_ascii_uppercase());
    let short_header = &valid_header[..valid_header.len() - 1];
    let long_header = format!("{valid_header}0");
    let non_hex_low = format!("sha256={}g", "a".repeat(63));
    let non_hex_high = format!("sha256=g{}", "a".repeat(63));
    let nibble_slash = format!("sha256={}/", "0".repeat(63));
    let nibble_colon = format!("sha256={}:", "9".repeat(63));
    let nibble_backtick = format!("sha256={}`", "a".repeat(63));
    let padded_header = format!(" {valid_header}");

    for malformed in [
        "",
        "sha1=757107ea0eb2509fc211221cce984b8a37570b6d",
        "SHA256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17",
        &valid_header["sha256=".len()..],
        &uppercase_header,
        short_header,
        &long_header,
        &non_hex_low,
        &non_hex_high,
        &nibble_slash,
        &nibble_colon,
        &nibble_backtick,
        &padded_header,
    ] {
        assert_eq!(
            project_config::verify_github_signature(secret, payload, malformed),
            project_config::SignatureCheck::MalformedHeader,
            "expected malformed header {malformed:?}",
        );
    }
}

#[test]
fn enforces_webhook_payload_size_cap_and_event_header_validation() {
    let exact_max = vec![b' '; project_config::WEBHOOK_PAYLOAD_BYTES_MAX];
    assert_eq!(
        project_config::parse_github_webhook("ping", &exact_max),
        Ok(project_config::ParsedWebhookEvent::Ignored(project_config::IgnoreReason::Ping)),
    );

    let over_max = vec![b' '; project_config::WEBHOOK_PAYLOAD_BYTES_MAX + 1];
    assert_eq!(
        project_config::parse_github_webhook("ping", &over_max),
        Err(project_config::WebhookParseError::PayloadTooLarge {
            bytes: project_config::WEBHOOK_PAYLOAD_BYTES_MAX + 1,
            max: project_config::WEBHOOK_PAYLOAD_BYTES_MAX,
        }),
    );

    let max_event = "a".repeat(project_config::WEBHOOK_EVENT_NAME_MAX_LEN);
    let over_event = "a".repeat(project_config::WEBHOOK_EVENT_NAME_MAX_LEN + 1);
    assert_eq!(
        project_config::parse_github_webhook(&max_event, b"{}"),
        Ok(project_config::ParsedWebhookEvent::Ignored(
            project_config::IgnoreReason::UnsupportedEvent,
        )),
    );

    for bad_event in ["", " ", "push\n", "pull request", "push\0", "push\x7f", &over_event] {
        assert_eq!(
            project_config::parse_github_webhook(bad_event, b"{}"),
            Err(project_config::WebhookParseError::InvalidEventName),
            "expected invalid event name {bad_event:?}",
        );
    }

    for ignored_event in ["issues", "star", "release", "workflow_run"] {
        assert_eq!(
            project_config::parse_github_webhook(ignored_event, b"{}"),
            Ok(project_config::ParsedWebhookEvent::Ignored(
                project_config::IgnoreReason::UnsupportedEvent,
            )),
        );
    }
}

#[test]
fn parses_push_events_and_ignores_tags_deletes_and_non_branch_refs() {
    let payload = push_json(
        "refs/heads/release/v1",
        SAMPLE_SHA,
        false,
        "https://GITHUB.COM/lorenzolfm/elo",
        "https://github.com:443/lorenzolfm/elo.git",
    );
    let parsed = project_config::parse_github_webhook("push", &payload).unwrap();
    let project_config::ParsedWebhookEvent::Event(project_config::WebhookEvent::Push(push)) =
        parsed
    else {
        panic!("expected parsed push event, got {parsed:?}");
    };
    assert_eq!(push.repo_url(), "https://github.com/lorenzolfm/elo");
    assert_eq!(push.branch(), "release/v1");
    assert_eq!(push.commit_sha(), SAMPLE_SHA);

    let clone_only = format!(
        "{{\"ref\":\"refs/heads/main\",\"after\":{SAMPLE_SHA:?},\
         \"repository\":{{\"clone_url\":\"https://GitHub.com/lorenzolfm/elo.git\"}}}}"
    );
    let parsed_clone = project_config::parse_github_webhook("push", clone_only.as_bytes()).unwrap();
    let project_config::ParsedWebhookEvent::Event(event) = parsed_clone else {
        panic!("expected push event from clone_url");
    };
    assert_eq!(event.repo_url(), "https://github.com/lorenzolfm/elo");
    assert_eq!(event.target_branch(), "main");
    assert_eq!(event.commit_sha(), SAMPLE_SHA);

    let tag_push = push_json(
        "refs/tags/v0.1.0",
        SAMPLE_SHA,
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &tag_push),
        Ok(project_config::ParsedWebhookEvent::Ignored(project_config::IgnoreReason::TagPush)),
    );

    let notes_push = push_json(
        "refs/notes/commits",
        SAMPLE_SHA,
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &notes_push),
        Ok(project_config::ParsedWebhookEvent::Ignored(
            project_config::IgnoreReason::UnsupportedRef,
        )),
    );

    let deleted_flag = push_json(
        "refs/heads/old-branch",
        SAMPLE_SHA,
        true,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &deleted_flag),
        Ok(project_config::ParsedWebhookEvent::Ignored(
            project_config::IgnoreReason::BranchDeleted,
        )),
    );

    let zero_after = push_json(
        "refs/heads/old-branch",
        ZERO_SHA,
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &zero_after),
        Ok(project_config::ParsedWebhookEvent::Ignored(
            project_config::IgnoreReason::BranchDeleted,
        )),
    );
}

#[test]
fn rejects_malformed_push_payloads() {
    assert!(matches!(
        project_config::parse_github_webhook("push", b"{not-json"),
        Err(project_config::WebhookParseError::InvalidJson { .. }),
    ));

    let missing_repo = format!("{{\"ref\":\"refs/heads/main\",\"after\":{SAMPLE_SHA:?}}}");
    assert_eq!(
        project_config::parse_github_webhook("push", missing_repo.as_bytes()),
        Err(project_config::WebhookParseError::MissingRepositoryUrl),
    );

    let empty_repo =
        format!("{{\"ref\":\"refs/heads/main\",\"after\":{SAMPLE_SHA:?},\"repository\":{{}}}}");
    assert_eq!(
        project_config::parse_github_webhook("push", empty_repo.as_bytes()),
        Err(project_config::WebhookParseError::MissingRepositoryUrl),
    );

    let missing_after = br#"{
        "ref":"refs/heads/main",
        "repository":{"html_url":"https://github.com/lorenzolfm/elo"}
    }"#;
    assert_eq!(
        project_config::parse_github_webhook("push", missing_after),
        Err(project_config::WebhookParseError::MissingCommitSha),
    );

    let bad_html_only = format!(
        "{{\"ref\":\"refs/heads/main\",\"after\":{SAMPLE_SHA:?},\
         \"repository\":{{\"html_url\":\"http://github.com/lorenzolfm/elo\"}}}}"
    );
    assert_eq!(
        project_config::parse_github_webhook("push", bad_html_only.as_bytes()),
        Err(project_config::WebhookParseError::InvalidRepositoryUrl {
            value: "http://github.com/lorenzolfm/elo".to_owned(),
        }),
    );

    let bad_clone_only = format!(
        "{{\"ref\":\"refs/heads/main\",\"after\":{SAMPLE_SHA:?},\
         \"repository\":{{\"clone_url\":\"http://github.com/lorenzolfm/elo.git\"}}}}"
    );
    assert_eq!(
        project_config::parse_github_webhook("push", bad_clone_only.as_bytes()),
        Err(project_config::WebhookParseError::InvalidRepositoryUrl {
            value: "http://github.com/lorenzolfm/elo.git".to_owned(),
        }),
    );

    let bad_html_with_clone = push_json(
        "refs/heads/main",
        SAMPLE_SHA,
        false,
        "http://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &bad_html_with_clone),
        Err(project_config::WebhookParseError::InvalidRepositoryUrl {
            value: "http://github.com/lorenzolfm/elo".to_owned(),
        }),
    );

    let bad_clone_with_html = push_json(
        "refs/heads/main",
        SAMPLE_SHA,
        false,
        "https://github.com/lorenzolfm/elo",
        "http://github.com/lorenzolfm/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &bad_clone_with_html),
        Err(project_config::WebhookParseError::InvalidRepositoryUrl {
            value: "http://github.com/lorenzolfm/elo.git".to_owned(),
        }),
    );

    let short_sha = push_json(
        "refs/heads/main",
        "0123456789abcdef",
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &short_sha),
        Err(project_config::WebhookParseError::InvalidCommitSha {
            value: "0123456789abcdef".to_owned(),
        }),
    );

    let mismatched_urls = push_json(
        "refs/heads/main",
        SAMPLE_SHA,
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/other/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &mismatched_urls),
        Err(project_config::WebhookParseError::MismatchedRepositoryUrls {
            html_url: "https://github.com/lorenzolfm/elo".to_owned(),
            clone_url: "https://github.com/other/elo".to_owned(),
        }),
    );

    let bad_branch = push_json(
        "refs/heads/bad..branch",
        SAMPLE_SHA,
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &bad_branch),
        Err(project_config::WebhookParseError::InvalidBranch { value: "bad..branch".to_owned() }),
    );

    let uppercase_sha = SAMPLE_SHA.to_ascii_uppercase();
    let bad_sha = push_json(
        "refs/heads/main",
        &uppercase_sha,
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    assert_eq!(
        project_config::parse_github_webhook("push", &bad_sha),
        Err(project_config::WebhookParseError::InvalidCommitSha { value: uppercase_sha }),
    );
}

#[test]
fn parses_pull_request_events_and_filters_actions_and_drafts() {
    for (action_name, expected_action) in [
        ("opened", project_config::PullRequestAction::Opened),
        ("synchronize", project_config::PullRequestAction::Synchronize),
        ("reopened", project_config::PullRequestAction::Reopened),
    ] {
        let payload = pull_request_json(
            action_name,
            42,
            false,
            "main",
            SAMPLE_SHA,
            "https://github.com/lorenzolfm/elo.git",
        );
        let parsed = project_config::parse_github_webhook("pull_request", &payload).unwrap();
        let project_config::ParsedWebhookEvent::Event(event) = parsed else {
            panic!("expected pull request event for {action_name}");
        };
        assert_eq!(event.repo_url(), "https://github.com/lorenzolfm/elo");
        assert_eq!(event.target_branch(), "main");
        assert_eq!(event.commit_sha(), SAMPLE_SHA);
        let project_config::WebhookEvent::PullRequest(pull_request) = event else {
            panic!("expected pull request variant for {action_name}");
        };
        assert_eq!(pull_request.repo_url(), "https://github.com/lorenzolfm/elo");
        assert_eq!(pull_request.base_branch(), "main");
        assert_eq!(pull_request.number(), nonzero(42));
        assert_eq!(pull_request.commit_sha(), SAMPLE_SHA);
        assert_eq!(pull_request.action(), expected_action);
    }

    for action_name in ["opened", "synchronize", "reopened"] {
        let draft_payload = pull_request_json(
            action_name,
            7,
            true,
            "main",
            SAMPLE_SHA,
            "https://github.com/lorenzolfm/elo",
        );
        assert_eq!(
            project_config::parse_github_webhook("pull_request", &draft_payload),
            Ok(project_config::ParsedWebhookEvent::Ignored(
                project_config::IgnoreReason::PullRequestDraft,
            )),
        );
    }

    for ignored_action in ["closed", "labeled", "edited", "assigned", "ready_for_review"] {
        let payload = pull_request_json(
            ignored_action,
            9,
            false,
            "main",
            SAMPLE_SHA,
            "https://github.com/lorenzolfm/elo",
        );
        assert_eq!(
            project_config::parse_github_webhook("pull_request", &payload),
            Ok(project_config::ParsedWebhookEvent::Ignored(
                project_config::IgnoreReason::PullRequestActionIgnored,
            )),
            "expected ignored action {ignored_action:?}",
        );
    }

    let nested_only_number = format!(
        "{{\
         \"action\":\"opened\",\
         \"pull_request\":{{\
           \"number\":99,\
           \"head\":{{\"sha\":{SAMPLE_SHA:?}}},\
           \"base\":{{\"ref\":\"main\"}}\
         }},\
         \"repository\":{{\"html_url\":\"https://github.com/lorenzolfm/elo\"}}\
         }}"
    );
    let parsed =
        project_config::parse_github_webhook("pull_request", nested_only_number.as_bytes())
            .unwrap();
    let project_config::ParsedWebhookEvent::Event(project_config::WebhookEvent::PullRequest(pr)) =
        parsed
    else {
        panic!("expected pull request event with nested number");
    };
    assert_eq!(pr.number(), nonzero(99));

    let top_level_only_number = format!(
        "{{\
         \"action\":\"opened\",\
         \"number\":88,\
         \"pull_request\":{{\
           \"head\":{{\"sha\":{SAMPLE_SHA:?}}},\
           \"base\":{{\"ref\":\"main\"}}\
         }},\
         \"repository\":{{\"html_url\":\"https://github.com/lorenzolfm/elo\"}}\
         }}"
    );
    let parsed_top =
        project_config::parse_github_webhook("pull_request", top_level_only_number.as_bytes())
            .unwrap();
    let project_config::ParsedWebhookEvent::Event(project_config::WebhookEvent::PullRequest(
        top_pr,
    )) = parsed_top
    else {
        panic!("expected pull request event with top-level number");
    };
    assert_eq!(top_pr.number(), nonzero(88));
}

#[test]
fn rejects_malformed_pull_request_payloads() {
    let mismatched_number = format!(
        "{{\
         \"action\":\"opened\",\
         \"number\":10,\
         \"pull_request\":{{\
           \"number\":11,\
           \"head\":{{\"sha\":{SAMPLE_SHA:?}}},\
           \"base\":{{\"ref\":\"main\"}}\
         }},\
         \"repository\":{{\"html_url\":\"https://github.com/lorenzolfm/elo\"}}\
         }}"
    );
    assert_eq!(
        project_config::parse_github_webhook("pull_request", mismatched_number.as_bytes()),
        Err(project_config::WebhookParseError::MismatchedPullRequestNumber {
            top_level: 10,
            nested: 11,
        }),
    );

    let zero_number = pull_request_json(
        "opened",
        0,
        false,
        "main",
        SAMPLE_SHA,
        "https://github.com/lorenzolfm/elo",
    );
    assert_eq!(
        project_config::parse_github_webhook("pull_request", &zero_number),
        Err(project_config::WebhookParseError::InvalidPullRequestNumber { value: 0 }),
    );

    let zero_sha = pull_request_json(
        "opened",
        5,
        false,
        "main",
        ZERO_SHA,
        "https://github.com/lorenzolfm/elo",
    );
    assert_eq!(
        project_config::parse_github_webhook("pull_request", &zero_sha),
        Err(project_config::WebhookParseError::InvalidCommitSha { value: ZERO_SHA.to_owned() }),
    );

    let missing_pr = b"{\"action\":\"opened\",\"number\":1}";
    assert_eq!(
        project_config::parse_github_webhook("pull_request", missing_pr),
        Err(project_config::WebhookParseError::MissingPullRequest),
    );

    assert!(matches!(
        project_config::parse_github_webhook("pull_request", b"{not-json"),
        Err(project_config::WebhookParseError::InvalidJson { .. }),
    ));

    let missing_number = format!(
        "{{\
         \"action\":\"opened\",\
         \"pull_request\":{{\
           \"head\":{{\"sha\":{SAMPLE_SHA:?}}},\
           \"base\":{{\"ref\":\"main\"}}\
         }},\
         \"repository\":{{\"html_url\":\"https://github.com/lorenzolfm/elo\"}}\
         }}"
    );
    assert_eq!(
        project_config::parse_github_webhook("pull_request", missing_number.as_bytes()),
        Err(project_config::WebhookParseError::MissingPullRequestNumber),
    );

    let missing_head = br#"{
        "action":"opened",
        "number":1,
        "pull_request":{"base":{"ref":"main"}},
        "repository":{"html_url":"https://github.com/lorenzolfm/elo"}
    }"#;
    assert_eq!(
        project_config::parse_github_webhook("pull_request", missing_head),
        Err(project_config::WebhookParseError::MissingPullRequestHead),
    );

    let missing_base = format!(
        "{{\
         \"action\":\"opened\",\
         \"number\":1,\
         \"pull_request\":{{\"head\":{{\"sha\":{SAMPLE_SHA:?}}}}},\
         \"repository\":{{\"html_url\":\"https://github.com/lorenzolfm/elo\"}}\
         }}"
    );
    assert_eq!(
        project_config::parse_github_webhook("pull_request", missing_base.as_bytes()),
        Err(project_config::WebhookParseError::MissingPullRequestBase),
    );

    let bad_base_branch = pull_request_json(
        "opened",
        5,
        false,
        "bad..branch",
        SAMPLE_SHA,
        "https://github.com/lorenzolfm/elo",
    );
    assert_eq!(
        project_config::parse_github_webhook("pull_request", &bad_base_branch),
        Err(project_config::WebhookParseError::InvalidBranch { value: "bad..branch".to_owned() }),
    );
}

#[test]
fn normalizes_repo_urls_consistently_and_rejects_invalid_ones() {
    let max_path = "a".repeat(project_config::REPO_URL_MAX_LEN - "https://example.com/".len());
    let max_url = format!("https://example.com/{max_path}");
    let over_url = format!("{max_url}a");
    for (input, expected) in [
        ("https://github.com/lorenzolfm/elo", "https://github.com/lorenzolfm/elo"),
        ("https://GITHUB.COM/lorenzolfm/elo.git", "https://github.com/lorenzolfm/elo"),
        ("HTTPS://GitHub.Com:443/lorenzolfm/elo.git", "https://github.com/lorenzolfm/elo"),
        ("https://Git.Example.Com:8443/Team/Repo.git", "https://git.example.com:8443/Team/Repo"),
        ("https://github.com/lorenzolfm/elo.git.git", "https://github.com/lorenzolfm/elo.git"),
        (max_url.as_str(), max_url.as_str()),
    ] {
        assert_eq!(
            project_config::normalize_repo_url(input),
            Some(expected.to_owned()),
            "expected normalized URL for {input:?}",
        );
    }

    for invalid in [
        "",
        "https:/",
        "https://",
        "http://github.com/lorenzolfm/elo",
        "git@github.com:lorenzolfm/elo.git",
        "https://github.com",
        "https://github.com/",
        "https://github.com:0/lorenzolfm/elo",
        "https://github.com:0443/lorenzolfm/elo",
        "https://github.com:65536/lorenzolfm/elo",
        "https://-bad.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo/",
        "https://github.com/lorenzolfm/.git",
        "https://github.com/lorenzolfm/..git",
        "https://github.com/lorenzolfm/...git",
        "https://github.com/lorenzolfm/elo?token=1",
        "https://github.com/lorenzolfm/elo#readme",
        "https://github.com/lorenzolfm/../elo",
        "https://user:pass@github.com/lorenzolfm/elo",
        over_url.as_str(),
    ] {
        assert_eq!(
            project_config::normalize_repo_url(invalid),
            None,
            "expected None for invalid repo URL {invalid:?}",
        );
    }
}

#[test]
fn evaluates_trigger_policy_with_empty_branches_fallback_and_allowlist() {
    let push_main_bytes = push_json(
        "refs/heads/main",
        SAMPLE_SHA,
        false,
        "https://GITHUB.COM/lorenzolfm/sample.git",
        "https://github.com/lorenzolfm/sample.git",
    );
    let project_config::ParsedWebhookEvent::Event(push_main) =
        project_config::parse_github_webhook("push", &push_main_bytes).unwrap()
    else {
        panic!("expected push event");
    };

    let push_release_bytes = push_json(
        "refs/heads/release",
        SAMPLE_SHA,
        false,
        "https://github.com/lorenzolfm/sample",
        "https://github.com/lorenzolfm/sample.git",
    );
    let project_config::ParsedWebhookEvent::Event(push_release) =
        project_config::parse_github_webhook("push", &push_release_bytes).unwrap()
    else {
        panic!("expected push event");
    };

    let pr_main_bytes = pull_request_json(
        "synchronize",
        42,
        false,
        "main",
        SAMPLE_SHA,
        "https://github.com/lorenzolfm/sample",
    );
    let project_config::ParsedWebhookEvent::Event(pr_main) =
        project_config::parse_github_webhook("pull_request", &pr_main_bytes).unwrap()
    else {
        panic!("expected PR event");
    };

    let pr_release_bytes = pull_request_json(
        "opened",
        43,
        false,
        "release",
        SAMPLE_SHA,
        "https://github.com/lorenzolfm/sample",
    );
    let project_config::ParsedWebhookEvent::Event(pr_release) =
        project_config::parse_github_webhook("pull_request", &pr_release_bytes).unwrap()
    else {
        panic!("expected PR event");
    };

    let default_fallback_cfg =
        config_with_triggers("https://GitHub.com/lorenzolfm/sample.git", "main", true, true, &[])
            .unwrap();
    assert_eq!(
        project_config::evaluate_trigger(&default_fallback_cfg, &push_main),
        project_config::TriggerDecision::Trigger {
            commit_sha: SAMPLE_SHA.to_owned(),
            ref_name: "refs/heads/main".to_owned(),
            reason: project_config::TriggerReason::Push { branch: "main".to_owned() },
        },
    );
    assert_eq!(
        project_config::evaluate_trigger(&default_fallback_cfg, &push_release),
        project_config::TriggerDecision::Skip(project_config::SkipReason::BranchNotAllowed),
    );
    assert_eq!(
        project_config::evaluate_trigger(&default_fallback_cfg, &pr_main),
        project_config::TriggerDecision::Trigger {
            commit_sha: SAMPLE_SHA.to_owned(),
            ref_name: "refs/pull/42/head".to_owned(),
            reason: project_config::TriggerReason::PullRequest {
                number: nonzero(42),
                base_branch: "main".to_owned(),
                action: project_config::PullRequestAction::Synchronize,
            },
        },
    );
    assert_eq!(
        project_config::evaluate_trigger(&default_fallback_cfg, &pr_release),
        project_config::TriggerDecision::Skip(project_config::SkipReason::BranchNotAllowed),
    );

    let allowlist_cfg = config_with_triggers(
        "https://github.com/lorenzolfm/sample",
        "main",
        true,
        true,
        &["release", "staging"],
    )
    .unwrap();
    assert_eq!(
        project_config::evaluate_trigger(&allowlist_cfg, &push_main),
        project_config::TriggerDecision::Skip(project_config::SkipReason::BranchNotAllowed),
    );
    assert_eq!(
        project_config::evaluate_trigger(&allowlist_cfg, &push_release),
        project_config::TriggerDecision::Trigger {
            commit_sha: SAMPLE_SHA.to_owned(),
            ref_name: "refs/heads/release".to_owned(),
            reason: project_config::TriggerReason::Push { branch: "release".to_owned() },
        },
    );
    assert_eq!(
        project_config::evaluate_trigger(&allowlist_cfg, &pr_main),
        project_config::TriggerDecision::Skip(project_config::SkipReason::BranchNotAllowed),
    );
    assert_eq!(
        project_config::evaluate_trigger(&allowlist_cfg, &pr_release),
        project_config::TriggerDecision::Trigger {
            commit_sha: SAMPLE_SHA.to_owned(),
            ref_name: "refs/pull/43/head".to_owned(),
            reason: project_config::TriggerReason::PullRequest {
                number: nonzero(43),
                base_branch: "release".to_owned(),
                action: project_config::PullRequestAction::Opened,
            },
        },
    );

    let different_repo_cfg =
        config_with_triggers("https://github.com/lorenzolfm/other", "main", true, true, &[])
            .unwrap();
    assert_eq!(
        project_config::evaluate_trigger(&different_repo_cfg, &push_main),
        project_config::TriggerDecision::Skip(project_config::SkipReason::RepositoryMismatch),
    );

    let bare_host_cfg =
        config_with_triggers("https://github.com", "main", true, true, &[]).unwrap();
    assert_eq!(
        project_config::evaluate_trigger(&bare_host_cfg, &push_main),
        project_config::TriggerDecision::Skip(project_config::SkipReason::RepositoryMismatch),
    );
}

#[test]
fn verifies_end_to_end_webhook_flow_against_elo_example_config() {
    let elo_config = project_config::parse(ELO_CONFIG).unwrap();
    let secret = b"homelab-elo-webhook-secret";

    let elo_push_bytes = push_json(
        "refs/heads/main",
        SAMPLE_SHA,
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    let push_sig = sign_payload(secret, &elo_push_bytes);
    assert_eq!(
        project_config::verify_github_signature(secret, &elo_push_bytes, &push_sig),
        project_config::SignatureCheck::Valid,
    );
    let project_config::ParsedWebhookEvent::Event(elo_push) =
        project_config::parse_github_webhook("push", &elo_push_bytes).unwrap()
    else {
        panic!("expected elo push event");
    };
    assert_eq!(
        project_config::evaluate_trigger(&elo_config, &elo_push),
        project_config::TriggerDecision::Skip(project_config::SkipReason::PushTriggersDisabled),
    );

    let elo_pr_bytes = pull_request_json(
        "opened",
        17,
        false,
        "main",
        SAMPLE_SHA,
        "https://GITHUB.COM/lorenzolfm/elo.git",
    );
    let project_config::ParsedWebhookEvent::Event(elo_pr) =
        project_config::parse_github_webhook("pull_request", &elo_pr_bytes).unwrap()
    else {
        panic!("expected elo PR event");
    };
    assert_eq!(
        project_config::evaluate_trigger(&elo_config, &elo_pr),
        project_config::TriggerDecision::Skip(
            project_config::SkipReason::PullRequestTriggersDisabled,
        ),
    );

    let foreign_push_bytes = push_json(
        "refs/heads/main",
        SAMPLE_SHA,
        false,
        "https://github.com/other/elo",
        "https://github.com/other/elo.git",
    );
    let project_config::ParsedWebhookEvent::Event(foreign_push) =
        project_config::parse_github_webhook("push", &foreign_push_bytes).unwrap()
    else {
        panic!("expected foreign push event");
    };
    assert_eq!(
        project_config::evaluate_trigger(&elo_config, &foreign_push),
        project_config::TriggerDecision::Skip(project_config::SkipReason::RepositoryMismatch),
    );

    let elo_opted_in = project_config::parse(
        &ELO_CONFIG
            .replace("on_push = false", "on_push = true")
            .replace("on_pull_request = false", "on_pull_request = true"),
    )
    .unwrap();
    assert_eq!(
        project_config::evaluate_trigger(&elo_opted_in, &elo_push),
        project_config::TriggerDecision::Trigger {
            commit_sha: SAMPLE_SHA.to_owned(),
            ref_name: "refs/heads/main".to_owned(),
            reason: project_config::TriggerReason::Push { branch: "main".to_owned() },
        },
    );
    assert_eq!(
        project_config::evaluate_trigger(&elo_opted_in, &elo_pr),
        project_config::TriggerDecision::Trigger {
            commit_sha: SAMPLE_SHA.to_owned(),
            ref_name: "refs/pull/17/head".to_owned(),
            reason: project_config::TriggerReason::PullRequest {
                number: nonzero(17),
                base_branch: "main".to_owned(),
                action: project_config::PullRequestAction::Opened,
            },
        },
    );

    let elo_feature_push_bytes = push_json(
        "refs/heads/feature",
        SAMPLE_SHA,
        false,
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
    );
    let project_config::ParsedWebhookEvent::Event(elo_feature_push) =
        project_config::parse_github_webhook("push", &elo_feature_push_bytes).unwrap()
    else {
        panic!("expected elo feature push event");
    };
    assert_eq!(
        project_config::evaluate_trigger(&elo_opted_in, &elo_feature_push),
        project_config::TriggerDecision::Skip(project_config::SkipReason::BranchNotAllowed),
    );
}

#[test]
fn formats_webhook_enums_and_errors_for_display() {
    assert_eq!(project_config::SignatureCheck::Valid.to_string(), "valid signature");
    assert_eq!(
        project_config::SignatureCheck::EmptySecret.to_string(),
        "webhook secret must not be empty",
    );
    assert!(project_config::SignatureCheck::MalformedHeader.to_string().contains("sha256="));
    assert!(project_config::SignatureCheck::InvalidSignature.to_string().contains("HMAC-SHA256"));

    assert_eq!(project_config::PullRequestAction::Opened.to_string(), "opened");
    assert_eq!(project_config::PullRequestAction::Synchronize.to_string(), "synchronize");
    assert_eq!(project_config::PullRequestAction::Reopened.to_string(), "reopened");

    for reason in [
        project_config::IgnoreReason::Ping,
        project_config::IgnoreReason::UnsupportedEvent,
        project_config::IgnoreReason::TagPush,
        project_config::IgnoreReason::UnsupportedRef,
        project_config::IgnoreReason::BranchDeleted,
        project_config::IgnoreReason::PullRequestDraft,
        project_config::IgnoreReason::PullRequestActionIgnored,
    ] {
        assert_ne!(reason.to_string(), "");
    }

    for skip in [
        project_config::SkipReason::RepositoryMismatch,
        project_config::SkipReason::PushTriggersDisabled,
        project_config::SkipReason::PullRequestTriggersDisabled,
        project_config::SkipReason::BranchNotAllowed,
    ] {
        assert_ne!(skip.to_string(), "");
    }

    assert_eq!(
        project_config::TriggerReason::Push { branch: "main".to_owned() }.to_string(),
        "push to main",
    );
    assert_eq!(
        project_config::TriggerReason::PullRequest {
            number: nonzero(7),
            base_branch: "main".to_owned(),
            action: project_config::PullRequestAction::Reopened,
        }
        .to_string(),
        "pull request #7 (reopened) targeting main",
    );

    for error in [
        project_config::WebhookParseError::PayloadTooLarge { bytes: 2, max: 1 },
        project_config::WebhookParseError::InvalidEventName,
        project_config::WebhookParseError::InvalidJson { message: "eof".to_owned() },
        project_config::WebhookParseError::MissingRepositoryUrl,
        project_config::WebhookParseError::InvalidRepositoryUrl { value: "http://x".to_owned() },
        project_config::WebhookParseError::MismatchedRepositoryUrls {
            html_url: "https://a/b".to_owned(),
            clone_url: "https://a/c".to_owned(),
        },
        project_config::WebhookParseError::InvalidBranch { value: "bad..".to_owned() },
        project_config::WebhookParseError::MissingCommitSha,
        project_config::WebhookParseError::InvalidCommitSha { value: "abc".to_owned() },
        project_config::WebhookParseError::MissingPullRequest,
        project_config::WebhookParseError::MissingPullRequestHead,
        project_config::WebhookParseError::MissingPullRequestBase,
        project_config::WebhookParseError::MissingPullRequestNumber,
        project_config::WebhookParseError::InvalidPullRequestNumber { value: 0 },
        project_config::WebhookParseError::MismatchedPullRequestNumber { top_level: 1, nested: 2 },
    ] {
        assert_ne!(error.to_string(), "");
    }
}
