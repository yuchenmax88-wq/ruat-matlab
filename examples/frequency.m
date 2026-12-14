% RC low-pass frequency response, R = 1000 ohm, C = 1 uF
omega = linspace(0,5000,101);
H = 1 ./ (1+1i*omega*0.001);
gain = abs(H);
phase = angle(H);
