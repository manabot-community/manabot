    #[test]
    fn long_tapped_lists_preserve_first_seen_slots_for_each_viewer() {
        let game = mountain_game(7);
        let owner = PlayerId(0);
        let hand = game.state.zones.zone_objects(ZoneType::Hand, owner);
        let objects: Vec<_> = hand.iter().copied().cycle().take(64).collect();
        for viewer in [owner, PlayerId(1)] {
            let visible = game.view_for_seat(viewer);
            let project = |indexed| {
                let mut out = Projection::new(&visible, true);
                let first = visible.reference(hand[0]);
                let definition = VisibleReference { object: None, ..first };
                for r in [first, definition, VisibleReference::player(1)] {
                    out.reference(field::TAPPED, r);
                }
                if indexed {
                    out.objects(field::TAPPED, &objects);
                } else {
                    out.field(field::TAPPED, &objects.len());
                    for &object in &objects {
                        out.object(field::TAPPED, object);
                    }
                }
                for r in [definition, first, VisibleReference::player(1)] {
                    out.reference(field::TAPPED, r);
                }
                let mut frame = ContinuationFrame::default();
                out.finish(&mut frame);
                frame
            };
            let mut indexed = project(true);
            let mut sequential = project(false);
            // Only the list writer adds a human-readable list summary.
            indexed.effect_execution_summary.clear();
            sequential.effect_execution_summary.clear();
            assert_eq!(indexed, sequential);
        }
    }

