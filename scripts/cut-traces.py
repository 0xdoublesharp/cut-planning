"""Pass real cut plans and independently corrupted copies to both checkers."""
import copy
import json
from pathlib import Path
import sys

root = Path(sys.argv[1])
jobs = [json.loads((root / 'cabinet.json').read_text())]
if (root / 'bindings.json').exists():
    jobs.extend(j for j in json.loads((root / 'bindings.json').read_text()) if j['accepted'])


def corrupt(original, label, change):
    case = copy.deepcopy(original)
    case['label'] += ' / ' + label
    case['accepted'] = False
    first, second = case['steps'][:2]
    op = case['solution']['operations'][first['operation_id']]['action']
    change(case, first, second, op)
    return case


def variants(j):
    yield j
    yield corrupt(j, 'stop out of reach', lambda c, s, t, a:
                  c['stops'].update({s['setup']['kind']: s['setup']['distance'] - 1}))
    yield corrupt(j, 'stale input', lambda c, s, t, a: t.update(input=s['input']))
    yield corrupt(j, 'different setting', lambda c, s, t, a: a.update(setting=a['setting'] + 1))
    yield corrupt(j, 'wrong child', lambda c, s, t, a:
                  s['outputs'][0]['id']['bounds'].update(width=0))
    yield corrupt(j, 'wrong blade band', lambda c, s, t, a:
                  s['kerf_region'].update(x=s['kerf_region']['x'] + 1))
    yield corrupt(j, 'premature completion', lambda c, s, t, a: c['steps'].pop())


def trace(c):
    job = c['problem']['job']
    stocks = [job['problem']['sheets'][i] for i in job['stock_indices']]
    passes, parts = [], []
    for i, layout in enumerate(job['layouts']):
        for p in layout['placements']:
            parts.append(dict(sheet_index=i, bounds={k: p[k] for k in ('x','y','width','height')}))
    for step in c['steps']:
        op = c['solution']['operations'][step['operation_id']]
        action = op['action']
        passes.append(dict(parent=step['input']['id'], children=[p['id'] for p in step['outputs']],
                           band=step['kerf_region'], edge=step['reference_edge'], setup=step['setup'],
                           rawParent=op['workpiece'], rawBand=action['kerf_region'],
                           rawChildren=action['children'], rawSetting=action['setting'],
                           rawEdge=action['reference_edge'], rawAxis=action['axis'], rawKerf=action['kerf']))
    return dict(label=c['label'], accepted=c['accepted'], passes=passes, parts=parts,
                machine=c['solution']['machine'], limits=c['stops'], count=c['solution']['counts']['cuts'],
                stocks=[{k: s[k] for k in ('width','height','kerf','edge_kerf_relief')} for s in stocks])


cases = [c for j in jobs for c in variants(j)]
(root / 'checks.json').write_text(json.dumps(cases))
(root / 'traces.json').write_text(json.dumps([trace(c) for c in cases]))
