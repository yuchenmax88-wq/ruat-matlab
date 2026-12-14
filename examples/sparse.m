% Symmetric positive definite tridiagonal matrix, [row column value]
T = [1 1 2; 1 2 -1; 2 1 -1; 2 2 2; 2 3 -1; 3 2 -1; 3 3 2];
b = [0; 0; 4];
x = cg(T,3,b);
residual = norm(spmv(T,3,x)-b);
