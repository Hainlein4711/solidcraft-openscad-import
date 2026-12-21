// Classic mounting bracket block with 2 M4 counterbored/through holes
w = 50;
d = 24;
h = 8;

difference() {
    cube([w, d, h]);
    for (x = [10, w - 10]) {
        translate([x, d / 2, -1])
            cylinder(h = h + 2, d = 4.4);
    }
    translate([15, 0, 4])
        cube([20, d + 1, h]);
}
