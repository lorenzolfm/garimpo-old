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

const BEL: char = '\u{7}';

fn escaped(parts: &[&str]) -> String {
    parts.join(&char::from(0x1b_u8).to_string())
}

fn distinct_lines(count: usize) -> Result<Vec<String>, String> {
    (0..count)
        .map(|index| {
            let word: Result<String, String> = format!("{index:x}")
                .chars()
                .map(|digit| {
                    let value = digit.to_digit(16).ok_or("not a hex digit")?;
                    let offset = u8::try_from(value).map_err(|error| error.to_string())?;
                    Ok(char::from(b'g' + offset))
                })
                .collect();
            Ok(format!("error {}", word?))
        })
        .collect()
}

#[test]
fn a_clean_line_is_capped_at_its_character_budget() {
    let cap = sentinel::template::LINE_MAX_CHARS;
    let long = "a".repeat(cap * 2);
    assert_eq!(sentinel::template::clean(&long), "a".repeat(cap));
    let full = format!("{} b", "a".repeat(cap));
    assert_eq!(sentinel::template::clean(&full), "a".repeat(cap));
    let one_short = format!("{} b", "a".repeat(cap - 1));
    assert_eq!(sentinel::template::clean(&one_short), "a".repeat(cap - 1));
    let fits = format!("{} b", "a".repeat(cap - 2));
    assert_eq!(sentinel::template::clean(&fits), fits);
}

#[test]
fn spaces_count_towards_the_clean_line_budget() {
    let cleaned = sentinel::template::clean(&"a ".repeat(sentinel::template::LINE_MAX_CHARS));
    assert_eq!(cleaned.chars().count(), sentinel::template::LINE_MAX_CHARS - 1);
    assert!(cleaned.starts_with("a a a"));
    assert!(cleaned.ends_with(" a"));
}

#[test]
fn operating_system_commands_end_at_bell_or_string_terminator() {
    let by_bell = escaped(&["", &format!("]0;title{BEL}rest")]);
    assert_eq!(sentinel::template::clean(&by_bell), "rest");
    let by_terminator = escaped(&["", "]0;title", "\\rest"]);
    assert_eq!(sentinel::template::clean(&by_terminator), "rest");
    let by_bare_escape = escaped(&["", "]0;title", "Xrest"]);
    assert_eq!(sentinel::template::clean(&by_bare_escape), "Xrest");
}

#[test]
fn a_date_is_stripped_only_with_what_belongs_to_its_timestamp() {
    let cases = [
        ("2026-12-12 boom", "boom"),
        ("2026-12-12Xfoo bar", "Xfoo bar"),
        ("2026-12-12] x", "] x"),
        ("[2026-12-12 boom", "boom"),
        ("[2026-12-12] boom", "boom"),
        ("[2026-12-12 20:26:42] boom", "boom"),
        ("2026-12-12 20:26:42 5 errors", "5 errors"),
        ("2026-12-12 - done", "- done"),
        ("2026-12-12T1 5 x", "5 x"),
    ];
    for (line, expected) in cases {
        assert_eq!(sentinel::template::clean(line), expected, "{line}");
    }
}

#[test]
fn a_uuid_is_masked_only_between_word_boundaries() {
    let uuid = "550e8400-e29b-41d4-a716-446655440000";
    assert_eq!(sentinel::template::template(&format!("{uuid} done")), "<uuid> done");
    assert_eq!(sentinel::template::template(&format!("at {uuid}")), "at <uuid>");
    assert_eq!(
        sentinel::template::template(&format!("id {uuid}abc")),
        "id <hex>-e<num>b-<num>d<num>-a<num>abc"
    );
}

#[test]
fn words_mixing_digits_and_letters_are_masked_by_their_exact_shape() {
    let cases = [
        ("got abc1", "got abc<num>"),
        ("got 0xzz9", "got <num>xzz<num>"),
        ("got 0x", "got <num>x"),
        ("got 0xab", "got <hex>"),
        ("got 123abc", "got <num>abc"),
        ("got 123abcd", "got <hex>"),
        ("got 123456789abcd", "got <hex>"),
        ("got 123defg", "got <num>defg"),
        ("got x1y22z", "got x<num>y<num>z"),
        ("got a1b22c", "got <hex>"),
        ("got abcdef12", "got <hex>"),
        ("got abcde1", "got <hex>"),
        ("got abcd1", "got abcd<num>"),
        ("got user1234567x", "got <id>"),
        ("got user12345xy", "got user<num>xy"),
    ];
    for (line, expected) in cases {
        assert_eq!(sentinel::template::template(line), expected, "{line}");
    }
}

#[test]
fn templates_past_the_tracking_cap_are_counted_as_other_templates() {
    let cap = sentinel::template::DISTINCT_MAX;
    let lines = distinct_lines(cap + 3).unwrap();
    let ranked = sentinel::template::cluster(lines.iter().map(String::as_str), cap + 5);
    assert_eq!(ranked.len(), cap + 1);
    let other = &ranked[cap];
    assert_eq!(other.template(), "<other templates>");
    assert_eq!(other.count(), 3);
    assert_eq!(other.example(), "");
    let full = sentinel::template::cluster(lines.iter().map(String::as_str), cap);
    assert_eq!(full.len(), cap);
    assert!(full.iter().all(|entry| entry.template() != "<other templates>"));
}

#[test]
fn ties_in_count_are_ranked_by_template() {
    let ranked = sentinel::template::cluster(["b x", "a x", "b x", "c x", "a x"], 3);
    let order: Vec<(&str, usize)> =
        ranked.iter().map(|entry| (entry.template(), entry.count())).collect();
    assert_eq!(order, [("a x", 2), ("b x", 2), ("c x", 1)]);
}
