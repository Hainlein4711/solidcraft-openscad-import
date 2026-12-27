// $fn = 6 is a real hexagon, not a circle.
module nut(d, hole, h) {
    difference() {
        cylinder(d = d, h = h, $fn = 6);
        translate([0, 0, -1]) children(0);
    }
}
nut(10, 5, 4) cylinder(d = 5, h = 6);
