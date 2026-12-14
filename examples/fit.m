% 合成数据，电流单位 A，电压单位 V
I = [0.001; 0.002; 0.003; 0.004; 0.005];
V = [1.01; 1.99; 3.00; 3.99; 5.01];
Rfit = I \ V;
predicted = I * Rfit;
residual = V - predicted;
rmse = sqrt(mean(residual .* residual));
