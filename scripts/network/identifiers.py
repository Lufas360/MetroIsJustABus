"""Stable identifiers built from stable parts (R7). Consumers treat them as opaque."""
import re
import unicodedata


def plain(text):
    """Lowercase ASCII words of `text`, without diacritics."""
    decomposed = unicodedata.normalize("NFKD", text)
    ascii_only = "".join(c for c in decomposed if not unicodedata.combining(c))
    return re.sub(r"[^a-z0-9]+", " ", ascii_only.lower()).strip()


def slug(text):
    return plain(text).replace(" ", "-")


def stop_id(name, aliases):
    return aliases.get(name, slug(name))


def variant_id(line, origin, destination, aliases):
    return f"{line}-{stop_id(origin, aliases)}-{stop_id(destination, aliases)}"
