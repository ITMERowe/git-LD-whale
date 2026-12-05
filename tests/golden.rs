use chrono::NaiveDate;
use git_tulkun::coat::{parse_hex_color, TulkunCoat};
use git_tulkun::history::{
    summarize_calendar_window, AccountSnapshot, ContributionDay, ContributionWindow, LanguageShare,
};
use git_tulkun::output::{encode_gif, encode_share_card_webp, encode_webp};
use git_tulkun::render::{
    render_share_card_frame, render_still_frame, render_swim_frame, CameraView, TulkunBiology,
};

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn demo_snapshot(commits: u64) -> AccountSnapshot {
    AccountSnapshot {
        login: "test-user".to_owned(),
        account_id: 42,
        observed_on: NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
        total_contributions: commits,
        monthly_contributions: commits,
        current_streak: 7,
        longest_streak: 21,
        languages: vec![
            LanguageShare {
                name: "Rust".to_owned(),
                hex_color: "#dea584".to_owned(),
                repo_count: 10,
            },
            LanguageShare {
                name: "TypeScript".to_owned(),
                hex_color: "#3178c6".to_owned(),
                repo_count: 6,
            },
        ],
        top_repos: Vec::new(),
        public_repos: 0,
        total_repos: 0,
        active_days: 0,
        window_days: 0,
    }
}

#[test]
fn stage_boundaries_cover_zero_to_bull_log_scale() {
    let s0 = TulkunBiology::from_commits(0);
    assert_eq!(s0.stage_name(), "Baby Tulkun Calf");
    assert_eq!(s0.hud_stage_label(), "STAGE 1: BABY CALF");

    let s1 = TulkunBiology::from_commits(149);
    assert_eq!(s1.hud_stage_label(), "STAGE 1: BABY CALF");

    let s2 = TulkunBiology::from_commits(150);
    assert_eq!(s2.hud_stage_label(), "STAGE 2: YEARLING CALF");

    let s3 = TulkunBiology::from_commits(500);
    assert_eq!(s3.hud_stage_label(), "STAGE 3: ADOLESCENT");

    let s4 = TulkunBiology::from_commits(1200);
    assert_eq!(s4.hud_stage_label(), "STAGE 4: MATURE TULKUN");

    let s5 = TulkunBiology::from_commits(2500);
    assert_eq!(s5.hud_stage_label(), "STAGE 5: ADULT BULL");
    assert!(s5.body_len > s0.body_len);
}

#[test]
fn annual_vs_rolling_365_window_summary() {
    let observed = NaiveDate::from_ymd_opt(2026, 2, 10).unwrap();
    let days = vec![
        ContributionDay {
            date: NaiveDate::from_ymd_opt(2025, 11, 15).unwrap(),
            count: 400,
        },
        ContributionDay {
            date: NaiveDate::from_ymd_opt(2026, 1, 20).unwrap(),
            count: 120,
        },
        ContributionDay {
            date: NaiveDate::from_ymd_opt(2026, 2, 10).unwrap(),
            count: 30,
        },
    ];

    let (annual_total, annual_month, _, _) =
        summarize_calendar_window(&days, observed, ContributionWindow::Annual);
    assert_eq!(annual_total, 150);
    assert_eq!(annual_month, 30);

    let (rolling_total, _, _, _) =
        summarize_calendar_window(&days, observed, ContributionWindow::Rolling365);
    assert_eq!(rolling_total, 550);
}

#[test]
fn hex_color_parser_handles_valid_and_invalid_strings() {
    assert_eq!(parse_hex_color("#dea584"), Some([222, 165, 132]));
    assert_eq!(parse_hex_color("3178c6"), Some([49, 120, 198]));
    assert_eq!(parse_hex_color("#123"), None);
}

#[test]
fn deterministic_golden_hash_for_still_png_and_share_card() {
    let snap = demo_snapshot(1250);
    let coat = TulkunCoat::from_snapshot(&snap, false);

    let frame_a = render_still_frame(&snap, &coat, CameraView::Side);
    let frame_b = render_still_frame(&snap, &coat, CameraView::Side);
    assert_eq!(frame_a, frame_b);

    let webp_a = encode_webp(&frame_a).expect("encode_webp succeeds");
    let webp_b = encode_webp(&frame_b).expect("encode_webp succeeds");
    assert_eq!(fnv1a_64(&webp_a), fnv1a_64(&webp_b));
    assert!(webp_a.len() >= 12 && &webp_a[0..4] == b"RIFF" && &webp_a[8..12] == b"WEBP");
    let rgba_hash = fnv1a_64(frame_a.as_rgba_bytes());
    println!("GOLDEN_RGBA_HASH=0x{rgba_hash:016x}");
    assert_eq!(rgba_hash, fnv1a_64(frame_b.as_rgba_bytes()));

    let swim_0 = render_swim_frame(&snap, &coat, CameraView::Side, 0);
    let swim_1 = render_swim_frame(&snap, &coat, CameraView::Side, 24);
    let gif_bytes = encode_gif(&[swim_0, swim_1], &[]).expect("encode_gif succeeds");
    assert!(gif_bytes.starts_with(b"GIF89a"));

    let card = render_share_card_frame(&snap, &coat, CameraView::Side);
    let card_webp = encode_share_card_webp(&card).expect("encode_share_card_webp succeeds");
    assert!(card_webp.len() >= 12 && &card_webp[0..4] == b"RIFF" && &card_webp[8..12] == b"WEBP");
}

#[test]
fn deterministic_breach_portrait_rendering() {
    let snap = demo_snapshot(2800);
    let coat = TulkunCoat::from_snapshot(&snap, true);

    let frame_a = render_still_frame(&snap, &coat, CameraView::Breach);
    let frame_b = render_still_frame(&snap, &coat, CameraView::Breach);
    assert_eq!(frame_a, frame_b);
    assert_eq!(frame_a.width, 240);
    assert_eq!(frame_a.height, 300);
    assert!(frame_a.height > frame_a.width);

    let f0 = render_swim_frame(&snap, &coat, CameraView::Breach, 0);
    let f1 = render_swim_frame(&snap, &coat, CameraView::Breach, 18);
    let gif_bytes = encode_gif(&[f0, f1], &[]).expect("encode_gif succeeds for breach");
    assert!(gif_bytes.starts_with(b"GIF89a"));

    let card = render_share_card_frame(&snap, &coat, CameraView::Breach);
    let card_webp =
        encode_share_card_webp(&card).expect("encode_share_card_webp succeeds for breach");
    assert!(card_webp.len() >= 12 && &card_webp[0..4] == b"RIFF" && &card_webp[8..12] == b"WEBP");
}

#[test]
fn breach_jump_height_scales_by_stage() {
    let highest_y_above_water = |commits: u64| -> u32 {
        let snap = demo_snapshot(commits);
        let coat = TulkunCoat::from_snapshot(&snap, true);
        let mut best_y = u32::MAX;
        for f in (8_u32..=28).step_by(4) {
            let frame = render_swim_frame(&snap, &coat, CameraView::Breach, f);
            for y in 0..195_u32 {
                for x in 0..frame.width {
                    if frame.rgba_pixels[(y * frame.width + x) as usize][3] != 0 {
                        best_y = best_y.min(y);
                        break;
                    }
                }
            }
        }
        best_y
    };

    let calf_highest_y = highest_y_above_water(50);
    let bull_highest_y = highest_y_above_water(2800);
    assert!(calf_highest_y < 195);
    assert!(calf_highest_y > bull_highest_y + 30);
}
