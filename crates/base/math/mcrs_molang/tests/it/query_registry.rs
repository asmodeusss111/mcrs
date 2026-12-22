use mcrs_molang::{
    Argument, Arguments, ErrorKind, Literal, LiteralKey, Milestone, QueryBinding, QueryDeclaration,
    QueryHost, QueryRegistry, QuerySlot, Rate, Resolution, UseContext, ValueType,
};

#[test]
fn each_case_of_a_query_has_its_own_type_and_rate() {
    let mut registry = QueryRegistry::new(UseContext::Entity);
    registry.declare_family("property", Arguments::Strings(1));
    for (argument, result, rate) in [
        ("game:yaw", ValueType::Number, Rate::EntityFrame),
        ("game:mode", ValueType::String, Rate::EntityTick),
    ] {
        registry.declare_case(
            QueryDeclaration::entity("property", result, Arguments::Strings(1), rate),
            vec![LiteralKey::String(argument.into())],
        );
    }
    let bound = |slot, value_type, rate| {
        Resolution::Bound(QueryBinding {
            slot: QuerySlot(slot),
            value_type,
            rate,
        })
    };
    let text = |text| Argument::Literal(Literal::String(text));
    for (arguments, expected) in [
        (
            vec![text("game:yaw")],
            Ok(bound(0, ValueType::Number, Rate::EntityFrame)),
        ),
        (
            vec![text("game:mode")],
            Ok(bound(1, ValueType::String, Rate::EntityTick)),
        ),
        (vec![text("game:other")], Ok(Resolution::UnknownCase)),
        (vec![Argument::Dynamic], Err(ErrorKind::StaticType)),
        (vec![], Err(ErrorKind::Arity)),
    ] {
        let resolved = registry.resolve_query("property", Some(&arguments), Milestone::Two);
        let resolved = resolved.map_err(|error| error.kind);
        assert_eq!(resolved, expected, "{arguments:?}");
    }
}
