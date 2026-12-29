use std::time::{Duration, Instant};

use super::{agent, setup};

#[test]
#[ignore = "timing: run with --release -- --ignored --nocapture"]
fn state_of_forty_agents_takes_under_a_millisecond() {
    let mut s = setup();
    s.set_base(&"- One line of instructions for the agent.\n".repeat(150));
    let home = s.home.path().to_path_buf();
    s.agents = (0..40)
        .map(|n| agent(&format!("a{n}"), home.join(format!(".a{n}/AGENTS.md"))))
        .collect();
    for n in 0..40 {
        let file = s.file_of(&format!("a{n}"));
        file.override_path = Some(file.path.with_file_name("AGENTS.override.md"));
    }
    let requests: Vec<_> = (0..40).map(|n| s.request(&format!("a{n}"), None)).collect();
    assert_eq!(s.sync_all(&requests).synced.len(), 40);

    let mut times: Vec<Duration> = (0..501)
        .map(|_| {
            let start = Instant::now();
            let state = s.prompts.state(&s.agents).unwrap();
            let elapsed = start.elapsed();
            assert_eq!(state.agents.len(), 40);
            elapsed
        })
        .collect();
    times.sort_unstable();
    println!("median {:?}, p95 {:?}", times[250], times[475]);
    assert!(times[250] < Duration::from_millis(1));
}
