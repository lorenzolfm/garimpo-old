const ATTIC_POOL: &str = "\u{1b}[2m2026-12-12T20:26:42.889348Z\u{1b}[0m \u{1b}[31mERROR\u{1b}[0m \
     \u{1b}[2mattic_server::error\u{1b}[0m\u{1b}[2m:\u{1b}[0m Database error: Failed to acquire \
     connection from pool: Connection pool timed out: Connection pool timed out\n";

const ATTIC_SLOW_1: &str = "\u{1b}[2m2026-12-12T20:26:42.889374Z\u{1b}[0m \u{1b}[31mERROR\u{1b}[0m \
     \u{1b}[2mtower_http::trace::on_failure\u{1b}[0m\u{1b}[2m:\u{1b}[0m response failed \
     \u{1b}[3mclassification\u{1b}[0m\u{1b}[2m=\u{1b}[0mStatus code: 500 Internal Server Error \
     \u{1b}[3mlatency\u{1b}[0m\u{1b}[2m=\u{1b}[0m171521 ms\n";

const ATTIC_SLOW_2: &str = "\u{1b}[2m2026-12-12T20:25:19.058840Z\u{1b}[0m \u{1b}[31mERROR\u{1b}[0m \
     \u{1b}[2mtower_http::trace::on_failure\u{1b}[0m\u{1b}[2m:\u{1b}[0m response failed \
     \u{1b}[3mclassification\u{1b}[0m\u{1b}[2m=\u{1b}[0mStatus code: 500 Internal Server Error \
     \u{1b}[3mlatency\u{1b}[0m\u{1b}[2m=\u{1b}[0m30001 ms\n";

#[test]
fn clean_strips_ansi_colours_and_the_leading_timestamp() {
    assert_eq!(
        sentinel::template::clean(ATTIC_POOL),
        "ERROR attic_server::error: Database error: Failed to acquire connection from pool: \
         Connection pool timed out: Connection pool timed out"
    );
}

#[test]
fn two_slow_requests_share_one_template() {
    let first = sentinel::template::template(ATTIC_SLOW_1);
    assert_eq!(
        first,
        "ERROR tower_http::trace::on_failure: response failed classification=Status code: <num> \
         Internal Server Error latency=<num> ms"
    );
    assert_eq!(first, sentinel::template::template(ATTIC_SLOW_2));
}

#[test]
fn identifiers_are_masked_by_shape() {
    let cases = [
        ("pod attic-5f7f8b676b-wkbqw failed", "pod attic-<hex>-wkbqw failed"),
        ("request 550e8400-e29b-41d4-a716-446655440000 done", "request <uuid> done"),
        ("addr 10.0.0.12:8080 refused", "addr <num> refused"),
        ("took 250ms then 3s", "took <num>ms then <num>s"),
        ("ptr 0x7ffd1234 bad", "ptr <hex> bad"),
        ("token abc123def456ghi789 used", "token <id> used"),
        ("node homelab-2 is down", "node homelab-<num> is down"),
        ("level=error ts=2026-12-12T20:26:42Z msg=x", "level=error ts=<num>T<num>Z msg=x"),
    ];
    for (line, expected) in cases {
        assert_eq!(sentinel::template::template(line), expected, "{line}");
    }
}

#[test]
fn timestamps_in_brackets_and_with_spaces_are_stripped() {
    assert_eq!(sentinel::template::clean("[2026-12-12 20:26:42,123] WARN x"), "WARN x");
    assert_eq!(sentinel::template::clean("2026-12-12 20:26:42.1+00:00 boom"), "boom");
    assert_eq!(sentinel::template::clean("20261212 not a date"), "20261212 not a date");
}

#[test]
fn invisible_and_control_characters_never_survive() {
    let cleaned = sentinel::template::clean("a\u{202E}b\u{200B}c\td\re\u{7}f");
    assert_eq!(cleaned, "abc d e f");
}

#[test]
fn clustering_ranks_templates_by_count_and_keeps_one_example() {
    let lines = [ATTIC_SLOW_1, ATTIC_POOL, ATTIC_SLOW_2, ATTIC_POOL, ATTIC_POOL, ""];
    let ranked = sentinel::template::cluster(lines, 5);
    assert_eq!(ranked.len(), 2);
    assert_eq!(ranked[0].count(), 3);
    assert!(ranked[0].template().contains("Connection pool timed out"));
    assert_eq!(ranked[1].count(), 2);
    assert!(ranked[1].example().ends_with("latency=171521 ms"));
    assert!(!ranked[1].example().contains('\u{1b}'));
}

#[test]
fn clustering_stops_tracking_new_templates_at_its_cap() {
    let lines: Vec<String> = (0..sentinel::template::DISTINCT_MAX + 10)
        .map(|index| {
            let word: String = format!("{index:x}")
                .chars()
                .map(|digit| char::from(b'g' + u8::try_from(digit.to_digit(16).unwrap()).unwrap()))
                .collect();
            format!("error {word}")
        })
        .collect();
    let ranked = sentinel::template::cluster(lines.iter().map(String::as_str), 2);
    assert_eq!(ranked.len(), 2);
    assert!(ranked.iter().all(|entry| entry.count() == 1));
}

proptest::proptest! {
    #[test]
    fn templates_are_bounded_and_single_line(line in "\\PC{0,3000}") {
        let template = sentinel::template::template(&line);
        proptest::prop_assert!(template.chars().count() <= sentinel::template::TEMPLATE_MAX_CHARS);
        proptest::prop_assert!(!template.contains('\n'));
        proptest::prop_assert!(!template.contains(char::from(0x1b_u8)));
    }

    #[test]
    fn numbers_never_change_the_template(a in 0_u64..1_000_000, b in 0_u64..1_000_000) {
        let left = sentinel::template::template(&format!("retry {a} after {b} ms"));
        let right = sentinel::template::template(&format!("retry {b} after {a} ms"));
        proptest::prop_assert_eq!(left, right);
    }
}
