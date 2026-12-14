% 衰减正弦波，时间单位为秒
t = linspace(0, 4, 601);
y = exp(-0.8 * t) .* sin(2 * pi * 1.5 * t);
energy = mean(y .* y);
