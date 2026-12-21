rotate([0, 0, 15])
linear_extrude(height = 6)
    polygon(points = [[0, 0], [30, 0], [24, 18], [4, 14]]);

translate([40, 10, 0])
scale([1.2, 0.8, 1])
linear_extrude(height = 8, center = true)
    circle(r = 7);
