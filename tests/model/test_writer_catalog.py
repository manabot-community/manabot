"""Writer catalogs preserve the rows a particular checkpoint learned."""

from manabot.model.writer_catalog import writer_catalog
import managym


def test_export_follows_policy_definition_and_naming_rows() -> None:
    catalog = writer_catalog()
    tokens = managym.catalog_tokens()
    assert catalog["world_digest"] == tokens["content_digest"]
    assert catalog["definition_keys"] == [
        key or name
        for key, name in zip(tokens["keys"], tokens["registry_names"], strict=True)
    ]
    assert catalog["naming_catalog"] == [
        {"name": candidate.name, "definition": candidate.definition}
        for candidate in managym.naming_catalog()
    ]
