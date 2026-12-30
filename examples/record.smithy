$version: "2"

namespace demo

use smithplates.capnp#ordinal
use smithplates.capnp#schema

integer Count

@schema(id: "0xeedcba9876543210")
structure Record {
    @ordinal(0)
    @required
    title: String

    @ordinal(1)
    count: Count = 7

    @ordinal(2)
    isActive: Boolean

    @ordinal(3)
    payload: Blob
}
