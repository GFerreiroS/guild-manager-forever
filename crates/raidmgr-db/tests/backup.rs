//! Copia de seguridad diaria (D-99).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use raidmgr_db::{Db, backup};

const DAY: i64 = 86_400_000;

fn names(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("raidmgr-"))
        .collect();
    v.sort();
    v
}

#[tokio::test]
async fn one_copy_a_day_keeping_the_last_n() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("t.db"), 1).await.unwrap();
    let backups = dir.path().join("backups");
    // 2026-12-10 12:00 UTC.
    let day0 = 1_796_904_000_000;
    // Primera copia; repetir el mismo día no hace otra.
    assert!(
        backup::daily(&db, &backups, 2, day0)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        backup::daily(&db, &backups, 2, day0 + 1000)
            .await
            .unwrap()
            .is_none()
    );
    // Tres días: se quedan las dos últimas.
    backup::daily(&db, &backups, 2, day0 + DAY).await.unwrap();
    backup::daily(&db, &backups, 2, day0 + 2 * DAY)
        .await
        .unwrap();
    assert_eq!(
        names(&backups),
        ["raidmgr-2026-12-11.db", "raidmgr-2026-12-12.db"]
    );
    // La copia es una base de datos completa que se puede abrir.
    let copy = Db::open(&backups.join("raidmgr-2026-12-12.db"), 1)
        .await
        .unwrap();
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM app_user")
        .fetch_one(&copy.read)
        .await
        .unwrap();
    assert_eq!(n, 0);
    let last = backup::latest(&backups).unwrap().unwrap();
    assert_eq!(
        (last.file.as_str(), last.count),
        ("raidmgr-2026-12-12.db", 2)
    );
    // keep = 0: desactivadas.
    assert!(
        backup::daily(&db, &backups, 0, day0 + 3 * DAY)
            .await
            .unwrap()
            .is_none()
    );
}
