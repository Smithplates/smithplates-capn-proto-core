@0xeedcba9876543210;

struct Record {
  title @0 :Text;
  count @1 :Int32 = 7;
  isActive @2 :BoolValue;
  payload @3 :Data;
}

struct BoolValue {
  value @0 :Bool;
}
