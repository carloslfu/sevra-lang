//! cargo run --example embed --no-default-features
use sevra::{Access, Moment, Observation, Result, Value, World, compile};

fn main() -> Result<()> {
    let start = Moment::parse("2026-12-17T08:00:00Z")?;
    let program = compile(include_str!("inventory.world"), Access::ReadOnly)?;
    let mut world = World::memory(program, start, Access::MockMail)?;
    let estimate = world.scalar("projected")?;
    assert!(estimate.provisional);
    assert_eq!(estimate.result, Ok(Value::Int(13)));
    println!("Expected stock after delivery: 13 units (forecast)");
    let early = world.read("simulate { set inbound.estimated = 1 query short }")?;
    assert_eq!(world.revision(), 0);
    println!("Preview: {}", serde_json::to_string(&early).unwrap());

    let at = start.plus(60).unwrap();
    let receipt = Observation::new("receiving desk", at, at).set("inbound.received", Value::Int(1));
    let delta = world.observe(receipt)?;
    assert_eq!(delta.proposals, ["Review the filter order"]);
    assert!(!world.scalar("projected")?.provisional);
    world.build(&world.check("build notice")?)?;
    let generation = world.generation("notice").unwrap();
    let reviewed = world.scalar("body(notice)")?;
    assert_eq!(
        reviewed.result,
        Ok(Value::Text("Filters remaining after delivery: 4".into()))
    );
    // This is a simulated decision by the trusted host.
    world.approve("notice", generation, "test reviewer", at.plus(30).unwrap())?;
    let pending = world.prepare(&world.check("commit notify")?, "stock-1")?;
    println!("Mock outbox: {}", world.commit(&pending)?.delivery.body);
    assert!(world.commit(&pending)?.replayed);
    assert_eq!(world.outbox().len(), 1);
    Ok(())
}
