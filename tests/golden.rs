use chrono::NaiveDate;
use git_ld_whale::battle::render_battle_overlays;
use git_ld_whale::coat::{parse_hex_color, TopCoat};
use git_ld_whale::history::{
    summarize_calendar_window, AccountSnapshot, ContributionDay, ContributionWindow, LanguageShare,
};
use git_ld_whale::hud::{render_hud, HUD_WIDTH};
use git_ld_whale::output::{encode_gif, encode_hud_webp};
use git_ld_whale::render::{render_frame, TulkunBiology, TOP_LOOP_FRAME_COUNT, TOP_POND_PIXELS};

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
        active_days: 0,
        window_days: 0,
    }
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
fn bigger_accounts_grow_bigger_whales() {
    assert!(TulkunBiology::from_commits(2500).body_len > TulkunBiology::from_commits(0).body_len);
}

#[test]
fn frames_are_deterministic_and_the_whale_stays_in_the_pond() {
    for commits in [50, 659, 2800] {
        let snap = demo_snapshot(commits);
        let coat = TopCoat::new(&snap);
        assert_eq!(
            render_frame(&snap, &coat, 30),
            render_frame(&snap, &coat, 30)
        );
        for f in (0..TOP_LOOP_FRAME_COUNT).step_by(15) {
            let frame = render_frame(&snap, &coat, f);
            assert_eq!(
                (frame.width, frame.height),
                (TOP_POND_PIXELS, TOP_POND_PIXELS)
            );
            let w = frame.width as usize;
            let touches_edge = frame.rgba_pixels.iter().enumerate().any(|(i, p)| {
                let (x, y) = (i % w, i / w);
                p[3] != 0 && (x == 0 || y == 0 || x == w - 1 || y == w - 1)
            });
            assert!(
                !touches_edge,
                "whale clipped at frame {f} for {commits} commits"
            );
        }
    }
}

#[test]
fn outputs_encode() {
    let snap = demo_snapshot(659);
    let coat = TopCoat::new(&snap);
    let frames = [render_frame(&snap, &coat, 0), render_frame(&snap, &coat, 1)];
    let size = TOP_POND_PIXELS * 2;
    let overlays = render_battle_overlays(&snap, "Test", size, size);
    let gif = encode_gif(&frames, &overlays).expect("encode_gif succeeds");
    assert!(gif.starts_with(b"GIF89a"));
    let card = encode_hud_webp(&render_hud(&snap, HUD_WIDTH)).expect("encode_hud_webp succeeds");
    assert!(card.len() >= 12 && &card[0..4] == b"RIFF" && &card[8..12] == b"WEBP");
}

#[test]
fn canon_colors_ignore_languages_and_fill_missing_ones() {
    let snap = demo_snapshot(659);
    let canon = TopCoat::canon();
    let from_two = TopCoat::new(&snap);
    assert_ne!(from_two.base, canon.base);
    assert_eq!(from_two.pale, canon.pale);
    assert_eq!(from_two.orca_saddle, canon.orca_saddle);
}
