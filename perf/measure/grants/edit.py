from pathlib import Path
d=Path("managym/src/flow")
p=d/'cast_permission.rs'
s=p.read_text().replace("let mut seen = std::collections::BTreeSet::new();","""// Every input below names a live exile appearance. Only one generation
        // of a slot can be live, so common slots need just one bit each.
        let mut seen = [0u64; 4];
        let mut overflow = BTreeSet::new();""").replace(".filter(move |object| seen.insert(*object))",""".filter(move |object| {
                let Some(word) = seen.get_mut(object.slot() / 64) else {
                    return overflow.insert(*object);
                };
                let mask = 1u64 << (object.slot() % 64);
                let first = *word & mask == 0;
                *word |= mask;
                first
            })""")
p.write_text(s)
p=d/'action.rs'
s=p.read_text().replace("    flow::{\n        cast_permission::PlayRoute,", """    fast_hash::FastHashMap,
    flow::{
        cast_permission::{PlayGrant, PlayRoute},""",1)
s=s.replace("    hand_cast: CastChoices,\n}", """    hand_cast: CastChoices,
    grants: &'a [PlayGrant],
    by_object: std::cell::OnceCell<FastHashMap<ObjectId, SmallVec<[&'a PlayGrant; 1]>>>,
}

impl<'a> PriorityWindow<'a> {
    // Build only if a face needs routes. Keep issuance order within each
    // appearance, including when other cards' grants intervene.
    fn grants_on(&self, object: ObjectId) -> impl Iterator<Item = &'a PlayGrant> + '_ {
        let (single, many) = match self.grants {
            [] => (None, None),
            [grant] => (Some(grant).filter(|g| g.object == object), None),
            grants => {
                let index = self.by_object.get_or_init(|| {
                    let mut index = FastHashMap::with_capacity_and_hasher(grants.len(), Default::default());
                    for grant in grants {
                        index.entry(grant.object).or_insert_with(SmallVec::new).push(grant);
                    }
                    index
                });
                (None, index.get(&object))
            }
        };
        single.into_iter().chain(many.into_iter().flatten().copied())
    }
}""",1)
s=s.replace("            hand_cast: CastChoices::default(),\n        };","""            hand_cast: CastChoices::default(),
            grants: &self.state.cast_permissions.grants,
            by_object: Default::default(),
        };
        let graveyard_grants = window.grants.iter().any(|grant| {
            self.state.zones.zone_of(grant.object) == Some(ZoneType::Graveyard)
        });""",1)
s=s.replace("&& self.state.cast_permissions.grants.is_empty()\n                    && !self.state.effects","&& !graveyard_grants\n                    && !self.state.effects",1).replace("|| self.issued_grants(object).next().is_some()","|| (graveyard_grants && window.grants_on(object).next().is_some())",1)
s=s.replace("permitted_priority_casts(player, object, profile, rules, window.hand_barred)","permitted_priority_casts(player, object, profile, rules, window.hand_barred, window.grants_on(object))")
p.write_text(s)
p=d/'play.rs'
s=p.read_text().replace('cast_permission::{PlayPermission, PlayRoute}', 'cast_permission::{PlayGrant, PlayPermission, PlayRoute}')
s=s.replace('    fn play_routes(\n        &self,',"""    fn play_routes<'a>(
        &self,""")
s=s.replace("    ) -> Cow<'static, [PlayRoute]> {","""        grants: impl Iterator<Item = &'a PlayGrant>,
    ) -> smallvec::SmallVec<[(PlayRoute, Option<&'a PlayGrant>); 4]> {""")
s=s.replace('return Cow::Borrowed(&[]);','return smallvec::SmallVec::new();',1)
s=s.replace('return Cow::Borrowed(&[PlayRoute::Hand]);','return smallvec::smallvec![(PlayRoute::Hand, None)];')
s=s.replace('let mut routes = Vec::new();\n        if hand {\n            routes.push(PlayRoute::Hand);','let mut routes = smallvec::SmallVec::new();\n        if hand {\n            routes.push((PlayRoute::Hand, None));')
s=s.replace("for (grant, caster) in self.play_grants_on(object) {\n            if caster == player","""for grant in grants {
            if zone.is_some() && self.grant_player(grant) == Some(player)""")
s=s.replace('routes.push(PlayRoute::Grant(grant.key));','routes.push((PlayRoute::Grant(grant.key), Some(grant)));')
s=s.replace('routes.push(PlayRoute::SelfCard(', 'routes.push((PlayRoute::SelfCard(').replace('u8::try_from(slot).expect("static ability slot"),\n                    ));','u8::try_from(slot).expect("static ability slot"),\n                    ), None));')
s=s.replace('                .filter(|route| !self.play_route_spent(player, *route)),\n        );\n        Cow::Owned(routes)','                .filter(|route| !self.play_route_spent(player, *route)).map(|route| (route,None)),\n        );\n        routes')
s=s.replace("        route: PlayRoute,\n        permission: &PlayPermission<'_>,","        permission: &PlayPermission<'_>,")
i=s.index('                let linked = match route {', s.index('fn permission_permits_spell'))
s=s[:i]+"""                let linked = match permission {
                    PlayPermission::Grant(grant) => grant.source,
                    PlayPermission::Static(entry) => Some(entry.source),
                    PlayPermission::Printed(_) => None,
                };
"""+s[s.index("                match linked {",i):]
s=s.replace('pub(super) fn permitted_priority_casts(\n        &self,',"""pub(super) fn permitted_priority_casts<'a>(
        &'a self,""")
s=s.replace("        hand_barred: bool,\n    ) -> impl Iterator<Item = CastChoices> + '_ {","""        hand_barred: bool,
        grants: impl Iterator<Item = &'a PlayGrant>,
    ) -> impl Iterator<Item = CastChoices> + 'a {""")
s=s.replace("self.play_routes(player, object, profile, zone, rules);","self.play_routes(player, object, profile, zone, rules, grants);")
s=s.replace("let route = routes[index];","let (route, grant) = routes[index];")
s=s.replace("""            let permission = self.resolve_play_permission(object, route);
            let permission = permission.as_ref()?;
            if !self.permission_permits_spell(player, object, profile, spell, route, permission)""","""            let permission = grant.map(PlayPermission::Grant)
                .or_else(|| self.resolve_play_permission(object, route));
            let permission = permission.as_ref()?;
            if !self.permission_permits_spell(player, object, profile, spell, permission)""")
s=s.replace("                self.cant_play_from_hand_on(&board, player),\n            )\n            .filter(|cast|", "                self.cant_play_from_hand_on(&board, player),\n                self.issued_grants(object),\n            )\n            .filter(|cast|")
p.write_text(s)
p=d/'statics.rs'
s=p.read_text().replace("            game.cant_play_from_hand_on(&board, player),\n        );", "            game.cant_play_from_hand_on(&board, player),\n            game.issued_grants(object),\n        );")
p.write_text(s)
