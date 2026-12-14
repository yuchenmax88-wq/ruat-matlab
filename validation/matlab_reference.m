% Optional comparison. Run from repository root in MATLAB after RUAT exports.
% No extra toolboxes. Datasets and tolerances are fixed before comparison.
for job = {'fit','solve','signal'}
    name = job{1};
    run(fullfile('examples',[name '.m']));
    folder = fullfile('out',name);
    file = fullfile(folder, 'workspace.json');
    output = jsondecode(fileread(file));
    switch name
        case 'fit'
            targets = {'Rfit','predicted','residual','rmse'};
            expected = {Rfit,predicted,residual,rmse};
        case 'solve'
            targets = {'X','residual'};
            expected = {X,residual};
        case 'signal'
            targets = {'t','y','energy'};
            expected = {t,y,energy};
    end
    for k=1:numel(targets)
        record = output.variables.(targets{k});
        actual = reshape(record.data, record.cols, record.rows).';
        ref = expected{k};
        assert(isequal(size(actual),size(ref)), 'Shape mismatch');
        delta = abs(actual(:) - ref(:));
        assert(all(delta <= 1e-11 + 1e-10*abs(ref(:))), 'Outside tolerance');
        fprintf('%s.%s  max abs error %.6g\n', name,targets{k},max(delta));
    end
end
