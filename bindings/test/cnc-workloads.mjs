// Shared by Node and the in-browser worker. No fixture or result grows with the order.
export function checkCapacity(startCnc, scale, sample = () => ({})) {
  const machine = {tools:[{feed_per_minute:60,clearance:0}], rapid_per_minute:60,
    change_seconds:0, engage_seconds:1};
  // Physical sheet count, panels across and down, operations per panel.
  const cases = [[2,1,1,300]];
  if (scale) cases.push([50,50,40,25], [100,100,100,25]);
  return cases.map(([sheets,width,height,passes]) => {
    const parts = width * height;
    const quantity = sheets * parts;
    const problem = {sheets:[{name:'s',width,height,quantity:sheets}],
      demands:[{name:'p',width:1,height:1,can_rotate:false,quantity}]};
    const template = Array.from({length:passes}, (_,i) => ({
      tool:0,start:[0,0],end:[0,0],distance:0,after:i ? [i-1] : [],
    }));
    const high = {};
    function measure() {
      for (const [name,value] of Object.entries(sample())) high[name] = Math.max(high[name] ?? 0,value);
    }
    const begin = performance.now();
    const stream = startCnc(problem,machine,[template],{},{max_solves:1});
    const summary = stream.summary();
    let copy = 0, count = 0, seconds = 0, firstMs;
    for (const {sheet_index,copy_indices,plan} of stream) {
      firstMs ??= performance.now() - begin;
      measure();
      if (sheet_index !== count++ || copy_indices.length !== parts ||
          plan.route.order.length !== parts * passes) throw new Error('Incomplete CNC sheet');
      for (const id of copy_indices) if (id !== copy++) throw new Error('Unexpected copy index');
      const seen = new Uint8Array(parts * passes);
      for (const i of plan.route.order) {
        const parent = plan.operations[i].after;
        if (seen[i] || plan.placement_indices[i] !== Math.floor(i / passes) ||
            (i % passes ? parent.length !== 1 || parent[0] !== i-1 || !seen[i-1] : parent.length !== 0)) {
          throw new Error('CNC replay failed');
        }
        seen[i] = 1;
      }
      seconds += plan.route.total_seconds;
    }
    if (count !== sheets || stream.status !== 'completed' || copy !== quantity ||
        summary.operation_count !== quantity * passes || summary.total_seconds !== seconds) {
      throw new Error('Incomplete CNC order');
    }
    return {sheets,quantity,operations:summary.operation_count,firstMs,elapsedMs:performance.now()-begin,
      machineSeconds:seconds,sampledPeakBytes:high};
  });
}
