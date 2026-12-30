@0xeedcba9876543210;

struct Record {
  title @0 :Text; # required: null is invalid
  count @1 :Int32 = 7; # default: 7
  isActive @2 :BoolValue; # optional: null means absent
  payload @3 :Data; # optional: null means absent
}

struct BoolValue {
  value @0 :Bool;
}
