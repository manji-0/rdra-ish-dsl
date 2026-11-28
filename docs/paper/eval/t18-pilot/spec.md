# Bike rental desk: requirements

Write an rdra-ish model (one file, `model.rdra`) of a bike rental desk. Use exactly these
identifiers, because other files will refer to them.

Entities:
- `Bike` with `id: Int @pk` and `state: Enum(available, rented, maintenance)`, default `available`.
  Bikes already exist; no use case creates them.
- `Rental` with `id: Int @pk`, `status: Enum(reserved, active, returned, cancelled)` (default
  `reserved`) and `deposit_paid: Bool` (default `false`). Every rental belongs to exactly one
  bike: `relate(Rental, Bike, N:1)`.

Use cases (exact names):
- `Reserve`: a customer reserves an available bike; this creates a rental for that bike.
- `PayDeposit`: the customer pays the deposit of a reserved rental.
- `StartRental`: the desk hands the bike over; the rental becomes active and the bike rented.
- `ReturnBike`: the customer returns the bike; the rental becomes returned and the bike available.
- `CancelRental`: a reservation is cancelled.
- `SendToMaintenance`: an available bike goes to maintenance.
- `Repair`: a bike in maintenance becomes available again.

Business rules:
1. A rental can only start after its deposit has been paid.
2. While a rental is active, its bike is rented.
3. A bike in maintenance never has an active rental.
4. Only a reserved rental can be cancelled.
5. Every active rental is eventually returned, provided returning is not starved.

State rules 1 to 4 as rules of the model, and rule 5 as a temporal property. Every use case must
be able to run.
