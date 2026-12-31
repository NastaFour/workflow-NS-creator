use std::collections::BTreeMap;
use std::fs;
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use workflow_creator::preview::{
    allocate_ephemeral_port, capture_log_watermarks, is_process_alive_with_creation_time,
    process_creation_time, read_log_deltas, reap_stale_lease, scrub_secret_env_vars, write_lease,
    AdvisoryMutex, ContainedChild, PreviewError,
};
use workflow_creator::schema::PreviewLease;
use workflow_creator::state::{now_ms, run_dir};

#[test]
fn secret_env_scrubbing_removes_secrets_and_preserves_runtime_vars() {
    let input = vec![
        ("PATH".to_string(), "/usr/bin".to_string()),
        ("LOCALAPPDATA".to_string(), "local".to_string()),
        ("NODE_PATH".to_string(), "node_modules".to_string()),
        ("HOME".to_string(), "home".to_string()),
        ("GEMINI_API_KEY".to_string(), "secret1".to_string()),
        ("OPENAI_API_KEY".to_string(), "secret2".to_string()),
        ("AWS_SECRET_ACCESS_KEY".to_string(), "secret3".to_string()),
        ("GITHUB_TOKEN".to_string(), "secret4".to_string()),
        ("CUSTOM_PASSWORD".to_string(), "secret5".to_string()),
    ];
    let kept: BTreeMap<String, String> = scrub_secret_env_vars(input).into_iter().collect();
    assert!(kept.contains_key("PATH"));
    assert!(kept.contains_key("LOCALAPPDATA"));
    assert!(kept.contains_key("NODE_PATH"));
    assert!(kept.contains_key("HOME"));
    assert!(!kept.contains_key("GEMINI_API_KEY"));
    assert!(!kept.contains_key("OPENAI_API_KEY"));
    assert!(!kept.contains_key("AWS_SECRET_ACCESS_KEY"));
    assert!(!kept.contains_key("GITHUB_TOKEN"));
    assert!(!kept.contains_key("CUSTOM_PASSWORD"));
}

#[test]
fn log_watermarks_read_only_new_bytes_and_reset_on_rotation(
) -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let log_file = temp.path().join("Editor.log");
    fs::write(&log_file, "old-line-1\nold-line-2\n")?;
    let globs = vec!["Editor.log".to_string(), "logs/*.log".to_string()];

    let wm = capture_log_watermarks(temp.path(), &globs)?;
    assert!(wm.contains_key("Editor.log"));

    fs::write(&log_file, "old-line-1\nold-line-2\nnew-event-ok\n")?;
    let deltas = read_log_deltas(temp.path(), &globs, &wm)?;
    let editor_delta = deltas.get("Editor.log").ok_or("missing Editor.log delta")?;
    assert_eq!(editor_delta, "new-event-ok\n");

    // Simulate rotation/truncation with shorter content.
    fs::write(&log_file, "fresh\n")?;
    let rotated = read_log_deltas(temp.path(), &globs, &wm)?;
    assert_eq!(
        rotated.get("Editor.log").map(String::as_str),
        Some("fresh\n")
    );
    Ok(())
}

#[test]
fn advisory_mutex_enforces_contention_and_reaps_stale_lock(
) -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let guard = AdvisoryMutex::acquire(temp.path(), "test-mutex", "run-a", 60)?;
    let busy = AdvisoryMutex::acquire(temp.path(), "test-mutex", "run-b", 60);
    assert!(matches!(busy, Err(PreviewError::MutexBusy { .. })));
    guard.release();

    // Write a stale lock owned by a dead PID with a nonce.
    let locks_dir = temp.path().join("WorkflowCreator").join("locks");
    fs::create_dir_all(&locks_dir)?;
    let lock_file = locks_dir.join("test-mutex.lock.json");
    fs::write(
        &lock_file,
        serde_json::json!({
            "mutex_name": "test-mutex",
            "run_id": "stale-run",
            "nonce": "00112233445566778899aabbccddeeff",
            "pid": 999999,
            "process_creation_time": "0",
            "acquired_at_ms": now_ms(),
            "ttl_ms": 60000
        })
        .to_string(),
    )?;
    let recovered = AdvisoryMutex::acquire(temp.path(), "test-mutex", "run-c", 60)?;
    let live_raw = fs::read_to_string(&lock_file)?;
    let live_json: serde_json::Value = serde_json::from_str(&live_raw)?;
    let live_nonce = live_json
        .get("nonce")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    assert!(!live_nonce.is_empty());
    assert_ne!(live_nonce, "00112233445566778899aabbccddeeff");
    recovered.release();

    // Very large TTL (u64::MAX) must NOT wrap as negative i64 and falsely expire.
    let self_pid = std::process::id();
    let self_ctime = process_creation_time(self_pid).ok_or("missing self creation time")?;
    fs::write(
        &lock_file,
        serde_json::json!({
            "mutex_name": "test-mutex",
            "run_id": "live-max-ttl",
            "nonce": "ffeeddccbbaa99887766554433221100",
            "pid": self_pid,
            "process_creation_time": self_ctime,
            "acquired_at_ms": now_ms(),
            "ttl_ms": u64::MAX
        })
        .to_string(),
    )?;
    let busy_max_ttl = AdvisoryMutex::acquire(temp.path(), "test-mutex", "run-d", 60);
    assert!(matches!(busy_max_ttl, Err(PreviewError::MutexBusy { .. })));
    let _ = fs::remove_file(&lock_file);
    Ok(())
}

#[test]
fn advisory_mutex_concurrent_threads_allow_exactly_one_winner(
) -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let root = Arc::new(temp.path().to_path_buf());
    let thread_count = 8usize;
    let barrier = Arc::new(Barrier::new(thread_count));
    let mut handles = Vec::with_capacity(thread_count);

    for idx in 0..thread_count {
        let root = Arc::clone(&root);
        let barrier = Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            let run_id = format!("race-run-{idx}");
            match AdvisoryMutex::acquire(&root, "race-mutex", &run_id, 60) {
                Ok(guard) => Ok(Some(guard)),
                Err(PreviewError::MutexBusy { .. }) => Ok(None),
                Err(err) => Err(err.to_string()),
            }
        }));
    }

    let mut winners = Vec::new();
    for handle in handles {
        if let Some(guard) = handle.join().map_err(|_| "worker thread panicked")?? {
            winners.push(guard);
        }
    }
    assert_eq!(
        winners.len(),
        1,
        "expected exactly 1 concurrent mutex winner"
    );
    for guard in winners {
        guard.release();
    }
    Ok(())
}

#[test]
fn advisory_mutex_concurrent_stale_lock_eviction_allows_exactly_one_winner(
) -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let locks_dir = temp.path().join("WorkflowCreator").join("locks");
    fs::create_dir_all(&locks_dir)?;
    let lock_file = locks_dir.join("stale-race-mutex.lock.json");
    fs::write(
        &lock_file,
        serde_json::json!({
            "mutex_name": "stale-race-mutex",
            "run_id": "preexisting-stale-run",
            "nonce": "00112233445566778899aabbccddeeff",
            "pid": 999999,
            "process_creation_time": "0",
            "acquired_at_ms": now_ms(),
            "ttl_ms": 60000
        })
        .to_string(),
    )?;

    let root = Arc::new(temp.path().to_path_buf());
    let thread_count = 8usize;
    let barrier = Arc::new(Barrier::new(thread_count));
    let mut handles = Vec::with_capacity(thread_count);

    for idx in 0..thread_count {
        let root = Arc::clone(&root);
        let barrier = Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            let run_id = format!("stale-race-run-{idx}");
            match AdvisoryMutex::acquire(&root, "stale-race-mutex", &run_id, 60) {
                Ok(guard) => {
                    std::thread::sleep(Duration::from_millis(80));
                    let lock_path = root
                        .join("WorkflowCreator")
                        .join("locks")
                        .join("stale-race-mutex.lock.json");
                    let raw = fs::read_to_string(&lock_path).ok();
                    let parsed: Option<serde_json::Value> =
                        raw.and_then(|s| serde_json::from_str(&s).ok());
                    let still_owner = parsed
                        .as_ref()
                        .and_then(|v| v.get("run_id"))
                        .and_then(|v| v.as_str())
                        == Some(run_id.as_str());
                    guard.release();
                    if still_owner {
                        "won"
                    } else {
                        "lost_ownership"
                    }
                }
                Err(PreviewError::MutexBusy { .. }) => "busy",
                Err(_) => "other_error",
            }
        }));
    }

    let mut winners = 0usize;
    let mut busy = 0usize;
    let mut unexpected = Vec::new();
    for handle in handles {
        match handle.join().map_err(|_| "worker thread panicked")? {
            "won" => winners += 1,
            "busy" => busy += 1,
            other => unexpected.push(other),
        }
    }
    assert!(
        unexpected.is_empty(),
        "unexpected thread outcomes: {unexpected:?}"
    );
    assert_eq!(
        winners, 1,
        "expected exactly 1 winner reclaiming stale lock"
    );
    assert_eq!(
        busy,
        thread_count - 1,
        "expected all other {} threads to observe MutexBusy",
        thread_count - 1
    );
    Ok(())
}

#[test]
fn grandchild_tcp_server_is_terminated_within_2_seconds() -> Result<(), Box<dyn std::error::Error>>
{
    let temp = tempfile::tempdir()?;
    let port = allocate_ephemeral_port()?;
    let addr = SocketAddr::from(([127, 0, 0, 1], port));

    let grandchild_script = format!(
        "const net=require('net');const s=net.createServer(()=>{{}});s.listen({port},'127.0.0.1',()=>{{process.stdout.write('READY');}});setTimeout(()=>{{}},30000);"
    );
    let parent_script = format!(
        "const {{spawn}}=require('child_process');spawn(process.execPath,['-e',{}],{{stdio:'inherit'}});setTimeout(()=>{{}},30000);",
        serde_json::to_string(&grandchild_script)?
    );

    let mut contained = ContainedChild::spawn(
        "node",
        &["-e".to_string(), parent_script],
        temp.path(),
        true,
    )?;

    let wait_deadline = Instant::now() + Duration::from_secs(5);
    let mut connected = false;
    while Instant::now() < wait_deadline {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok() {
            connected = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(connected, "grandchild TCP server failed to start on {addr}");

    contained.terminate();

    let stop_deadline = Instant::now() + Duration::from_secs(2);
    let mut still_open = true;
    while Instant::now() < stop_deadline {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_err() {
            still_open = false;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(
        !still_open,
        "grandchild TCP server stayed open after terminate()"
    );
    Ok(())
}

#[test]
fn kill_on_cleanup_false_leaves_process_alive_and_reap_cleans_lease(
) -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let pid;
    let creation_time;
    {
        let child = ContainedChild::spawn(
            "node",
            &["-e".to_string(), "setTimeout(()=>{},15000)".to_string()],
            temp.path(),
            false,
        )?;
        pid = child.pid();
        creation_time = child
            .creation_time()
            .ok_or("missing process creation time")?;
    }

    // Drop with kill_on_cleanup: false must NOT kill the process.
    assert_eq!(
        process_creation_time(pid).as_deref(),
        Some(creation_time.as_str())
    );

    let lease = PreviewLease {
        run_id: "lease-run".to_string(),
        pid,
        process_creation_time: creation_time.clone(),
        port: 0,
        ttl_ms: 15_000,
        started_at_ms: now_ms(),
    };
    write_lease(temp.path(), &lease)?;
    let reaped = reap_stale_lease(temp.path(), "lease-run")?;
    assert!(reaped);
    assert!(!is_process_alive_with_creation_time(pid, &creation_time));
    assert!(!run_dir(temp.path(), "lease-run")
        .join(".preview-lease.json")
        .exists());
    Ok(())
}

#[test]
fn advisory_mutex_expired_owner_cleanup_race_never_evicts_live_winner(
) -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let expired_owner = AdvisoryMutex::acquire(temp.path(), "expired-race-mutex", "owner-old", 0)?;
    std::thread::sleep(Duration::from_millis(15));

    let root = Arc::new(temp.path().to_path_buf());
    let contenders = 8usize;
    let barrier = Arc::new(Barrier::new(contenders + 1));

    let release_barrier = Arc::clone(&barrier);
    let release_thread = std::thread::spawn(move || {
        release_barrier.wait();
        expired_owner.release();
    });

    let mut handles = Vec::with_capacity(contenders);
    for idx in 0..contenders {
        let root = Arc::clone(&root);
        let barrier = Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            let run_id = format!("expired-winner-{idx}");
            match AdvisoryMutex::acquire(&root, "expired-race-mutex", &run_id, 60) {
                Ok(guard) => {
                    std::thread::sleep(Duration::from_millis(80));
                    let lock_path = root
                        .join("WorkflowCreator")
                        .join("locks")
                        .join("expired-race-mutex.lock.json");
                    let raw = fs::read_to_string(&lock_path).ok();
                    let parsed: Option<serde_json::Value> =
                        raw.and_then(|s| serde_json::from_str(&s).ok());
                    let still_owner = parsed
                        .as_ref()
                        .and_then(|v| v.get("run_id"))
                        .and_then(|v| v.as_str())
                        == Some(run_id.as_str());
                    guard.release();
                    if still_owner {
                        "won"
                    } else {
                        "lost_ownership"
                    }
                }
                Err(PreviewError::MutexBusy { .. }) => "busy",
                Err(_) => "other_error",
            }
        }));
    }

    release_thread
        .join()
        .map_err(|_| "release thread panicked")?;

    let mut winners = 0usize;
    let mut busy = 0usize;
    let mut unexpected = Vec::new();
    for handle in handles {
        match handle.join().map_err(|_| "worker thread panicked")? {
            "won" => winners += 1,
            "busy" => busy += 1,
            other => unexpected.push(other),
        }
    }
    assert!(
        unexpected.is_empty(),
        "unexpected thread outcomes: {unexpected:?}"
    );
    assert_eq!(
        winners, 1,
        "expected exactly 1 winner after expired owner race"
    );
    assert_eq!(
        busy,
        contenders - 1,
        "expected all other contenders to see MutexBusy"
    );
    Ok(())
}

#[test]
fn advisory_mutex_reclaims_corrupted_non_utf8_lock_file() -> Result<(), Box<dyn std::error::Error>>
{
    let temp = tempfile::tempdir()?;
    let locks_dir = temp.path().join("WorkflowCreator").join("locks");
    fs::create_dir_all(&locks_dir)?;
    let lock_file = locks_dir.join("corrupt-mutex.lock.json");
    fs::write(&lock_file, [0xffu8, 0xfe, 0x00, 0x80])?;

    let guard = AdvisoryMutex::acquire(temp.path(), "corrupt-mutex", "run-recovered", 60)?;
    let raw = fs::read_to_string(&lock_file)?;
    let parsed: serde_json::Value = serde_json::from_str(&raw)?;
    assert_eq!(
        parsed.get("run_id").and_then(|v| v.as_str()),
        Some("run-recovered")
    );
    guard.release();
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_cmd_batch_script_spawns_and_terminates_grandchild_within_2_seconds(
) -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let port = allocate_ephemeral_port()?;
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let batch_file = temp.path().join("start-server.cmd");
    let script = format!(
        "@echo off\r\nnode -e \"const net=require('net');const s=net.createServer(()=>{{}});s.listen({port},'127.0.0.1');setTimeout(()=>{{}},30000);\"\r\n"
    );
    fs::write(&batch_file, script)?;
    let batch_path = batch_file.to_string_lossy().into_owned();

    let mut contained = ContainedChild::spawn(&batch_path, &[], temp.path(), true)?;

    let wait_deadline = Instant::now() + Duration::from_secs(5);
    let mut connected = false;
    while Instant::now() < wait_deadline {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok() {
            connected = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(
        connected,
        "batch grandchild TCP server failed to start on {addr}"
    );

    contained.terminate();

    let stop_deadline = Instant::now() + Duration::from_secs(2);
    let mut still_open = true;
    while Instant::now() < stop_deadline {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_err() {
            still_open = false;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(
        !still_open,
        "batch grandchild TCP server stayed open after terminate()"
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_spawn_rejects_embedded_nul_in_exe_and_args() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let exe_err = ContainedChild::spawn("node\0evil", &[], temp.path(), true);
    match exe_err {
        Err(PreviewError::Io(err)) => {
            assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        }
        Ok(_) => return Err("expected InvalidInput error for NUL in exe".into()),
        Err(other) => return Err(format!("expected Io(InvalidInput), got {other:?}").into()),
    }

    let arg_err = ContainedChild::spawn("node", &["ok\0bad".to_string()], temp.path(), true);
    match arg_err {
        Err(PreviewError::Io(err)) => {
            assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        }
        Ok(_) => return Err("expected InvalidInput error for NUL in args".into()),
        Err(other) => return Err(format!("expected Io(InvalidInput), got {other:?}").into()),
    }
    Ok(())
}

#[tokio::test]
async fn wait_ready_probe_since_log_glob_ignores_stale_and_succeeds_on_delta(
) -> Result<(), Box<dyn std::error::Error>> {
    use workflow_creator::preview::wait_ready_probe_since;
    use workflow_creator::schema::{PreviewProfile, ReadyProbe};

    let temp = tempfile::tempdir()?;
    let logs_dir = temp.path().join("logs");
    fs::create_dir_all(&logs_dir)?;
    let log_file = logs_dir.join("studio.log");
    fs::write(&log_file, "stale-line-before-launch\n")?;

    let profile = PreviewProfile {
        launch_cmd: "echo ready".to_string(),
        ready_probe: ReadyProbe {
            kind: "log_glob".to_string(),
            url: None,
        },
        capture_cmd: None,
        ttl_secs: 5,
        kill_on_cleanup: false,
        log_watch_globs: vec!["logs/*.log".to_string()],
        mutex_name: None,
    };

    let wm = capture_log_watermarks(temp.path(), &profile.log_watch_globs)?;
    let stale_res = wait_ready_probe_since(
        &profile,
        temp.path(),
        0,
        Duration::from_millis(250),
        Some(&wm),
    )
    .await;
    assert!(
        matches!(stale_res, Err(PreviewError::ProbeTimeout { .. })),
        "expected ProbeTimeout on stale pre-existing log, got {stale_res:?}"
    );

    fs::write(&log_file, "stale-line-before-launch\nfresh-ready-event\n")?;
    let fresh_res = wait_ready_probe_since(
        &profile,
        temp.path(),
        0,
        Duration::from_millis(500),
        Some(&wm),
    )
    .await;
    assert!(
        fresh_res.is_ok(),
        "expected Ok on fresh delta, got {fresh_res:?}"
    );
    Ok(())
}
