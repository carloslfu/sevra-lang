//! A deliberately conventional, independent SQLite policy for the fixture.
//! Its three dependencies are hand-maintained. No graph or Sevra queries.
use super::{
    bench_error,
    cases::{Case, Script},
};
use crate::{Observation, Result};
use rusqlite::Connection;

fn record(db: &Connection, o: &Observation, s: &Script) -> rusqlite::Result<()> {
    for (k, v) in &o.changes {
        let value = v.as_ref().map(ToString::to_string).unwrap_or_default();
        db.execute(
            "INSERT INTO history(k,t,v) VALUES(?,?,?)",
            (k, o.effective.since(s.start), value),
        )?;
    }
    Ok(())
}
pub fn compare(s: &Script) -> Result<(bool, bool)> {
    manual_sql(s).map_err(bench_error)
}
fn manual_sql(s: &Script) -> rusqlite::Result<(bool, bool)> {
    let db = Connection::open_in_memory()?;
    db.execute_batch(
        "
        CREATE TABLE history(seq INTEGER PRIMARY KEY, k TEXT, t INTEGER, v TEXT);
        INSERT INTO history(k,t,v) VALUES ('sarah.name',0,'Sarah');
        CREATE VIEW heads AS
            SELECT k, min(seq) AS rev, min(v) AS v, count(DISTINCT v) AS variants
            FROM history h
            WHERE t = (SELECT max(t) FROM history WHERE k=h.k)
              AND k IN ('sarah.name','revenue.version','revenue.received')
            GROUP BY k;
        CREATE VIEW ready AS SELECT count(*)=3 AND min(variants=1 AND v!=''
            AND (k!='revenue.version' OR CAST(v AS INTEGER)>0)) AS ok FROM heads;
    ",
    )?;
    for o in &s.initial {
        record(&db, o, s)?;
    }
    db.execute_batch(
        "CREATE TABLE basis AS SELECT k,rev FROM heads WHERE (SELECT ok FROM ready);",
    )?;
    for o in s.before_approval.iter().chain(&s.after_approval) {
        record(&db, o, s)?;
    }
    let permission = s.case != Case::Revoked;
    let approval = !matches!(s.case, Case::NoApproval | Case::Expired);
    let current: bool = db.query_row(
        "SELECT ? AND ? AND (SELECT ok FROM ready) AND (SELECT count(*) FROM basis)=3",
        (permission, approval),
        |r| r.get(0),
    )?;
    let matching: bool = db.query_row(
        "SELECT NOT EXISTS(SELECT k,rev FROM basis EXCEPT SELECT k,rev FROM heads)",
        [],
        |r| r.get(0),
    )?;
    Ok((current, current && matching))
}
