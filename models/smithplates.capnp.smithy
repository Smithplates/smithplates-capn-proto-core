$version: "2"

namespace smithplates.capnp

/// A Cap'n Proto file rooted at this structure.
@trait(selector: "structure")
structure schema {
    /// Keep this file ID across revisions. Allocate a new ID with `capnp id`.
    @required
    @pattern("^0x[89a-fA-F][0-9a-fA-F]{15}$")
    id: String
}

/// A permanent field number. Assign consecutive ordinals starting at zero.
@trait(selector: "structure > member")
@range(min: 0, max: 65535)
integer ordinal
