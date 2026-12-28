// Printing IDs for the two matches in managym/examples/pitfight/sample.rs.
const mountain = "eace2c85-976c-425e-9800-5a6ccbd91b56";
const forest = "0000419b-0bba-4488-8f7a-6194544ce91e";
const dragon = "0c67a683-4e1d-4a64-952d-a1c27a34ed1d";
const stag = "451c8a79-1e8a-437d-836f-31155914c551";

function build(seat, hand, basics, sideboard, treasures = 0, poison = 0, upgrades = []) {
  const instances = (section, ids) => ids.map((scryfallId, index) => ({
    instanceId: `s${seat}-${section}${index}`, scryfallId,
  }));
  return {
    hand: instances("h", hand), basics: instances("b", basics),
    sideboard: instances("sb", [sideboard]), treasures, poison, upgrades,
  };
}

const red = [
  "09fd2d9c-1793-4beb-a3fb-7a869f660cd4", // Bonecrusher Giant
  "d573ef03-4730-45aa-93dd-e45ac1dbaf4a", // Lightning Bolt
  "5ab86a8a-7a0a-473e-9a97-da2fe0ab866c", // Captain Lannery Storm
];
const mountains = [mountain, mountain, mountain];
const charm = "d4ddf9cc-40a7-4b4f-bb51-b08171453c9a";

export const samples = {
  round1: { stage: 3, builds: [
    build(0, red, mountains, charm),
    build(1, [
      "82d5ce46-7118-4ede-ba1d-c387e7ce16e7", // Mantis Rider
      "0b1a46ab-95cb-4c24-924f-fc2afd4fcac7", // Mother of Runes
      "73f24785-c7b3-46ab-833e-666af3d86c63", // Voice of Victory
    ], ["b1623d57-4729-4796-b3f7-f1837a05c6ed", "90a57c0e-fa61-45ef-955d-d296403967d5", mountain],
    "5d6b5054-2224-4f68-9d82-3ed17c5dacc4"),
  ] },
  carryover: { stage: 4, builds: [
    build(0, [...red, dragon], mountains, charm, 2, 3, [{
      instanceId: "s0-u0", scryfallId: "57c57a16-328d-4c87-adf0-7af8f3515339",
      targetScryfallId: dragon, revealed: true,
    }]),
    build(1, [
      stag,
      "4c14ca74-fc08-46ea-926f-82d987f6798e", // Kitchen Finks
      "00065e7d-d73e-4093-aa1a-f0fe695a0ab5", // Pugnacious Hammerskull
      "096d3c0c-98e2-4cfc-a6e1-fddb0359c63f", // Prosperous Innkeeper
    ], [forest, forest, forest], "2478a8d2-ca44-4c42-8d75-dd9cb1b59f61", 1, 1, [{
      instanceId: "s1-u0", scryfallId: "167c6740-0625-4987-8fac-516aab564ca1",
      targetScryfallId: stag, revealed: false,
    }]),
  ] },
};
