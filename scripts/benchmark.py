# /// script
# requires-python = ">=3.12,<3.13"
# dependencies = ["ortools==9.15.6755", "rectpack==0.2.2"]
# ///
"""Run with uv run scripts/benchmark.py after building the native package."""
from functools import cache
from itertools import permutations
import json
from math import dist, isclose, prod
from pathlib import Path
from random import Random
from statistics import median
from subprocess import PIPE, Popen
from time import perf_counter

from ortools.sat.python import cp_model
import rectpack

SEED = 20261213
KERF = 3
WIDTH, HEIGHT = 2440, 1220


def plywood(index):
    # Recursively partition one to three padded sheets. On 8 of 12 jobs,
    # shorten one side of each panel to leave room for offcuts.
    rng = Random(SEED + 2000 + index)
    stock = [WIDTH + KERF, HEIGHT + KERF]
    parts = []
    for sheet in range(1 + index % 3):
        regions = [stock.copy()]
        while len(regions) < 5 + index // 3 + sheet % 2:
            slot = max(range(len(regions)), key=lambda i: prod(regions[i]) * rng.uniform(.74, 1.24))
            block = regions.pop(slot)
            axis = max(range(2), key=lambda a: block[a] / stock[a] * rng.uniform(.5, 1.6))
            ratio = rng.choice([.5, .5, .33, .67]) if index < 3 else rng.uniform(.27, .73)
            left, right = block.copy(), block.copy()
            left[axis] = round(block[axis] * ratio)
            right[axis] -= left[axis]
            regions.extend([left, right])
        for block in regions:
            if index % 3:
                a = rng.randrange(2)
                block[a] -= max(4, round(block[a] * rng.uniform(.03, .15)))
            parts.append(block)
    rng.shuffle(parts)
    demands = []
    for i, part in enumerate(parts):
        rng.shuffle(part)
        demands.append(dict(name=str(i), width=part[0]-KERF, height=part[1]-KERF,
                            quantity=1, can_rotate=True))
    return dict(sheets=[dict(name='ply', width=WIDTH, height=HEIGHT, kerf=KERF)], demands=demands)


class Slicing(rectpack.GuillotineBssfSas):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, merge=False, **kwargs)


def saw(call, problem, peer):
    if not peer:
        return call(problem=problem)
    packer = rectpack.newPacker(pack_algo=Slicing, rotation=True)
    packer.add_bin(WIDTH + KERF, HEIGHT + KERF, count=len(problem['demands']))
    for i, part in enumerate(problem['demands']):
        packer.add_rect(part['width'] + KERF, part['height'] + KERF, rid=i)
    start = perf_counter()
    packer.pack()
    ms = (perf_counter() - start) * 1000
    layouts = [dict(width=WIDTH, height=HEIGHT, placements=[]) for _ in packer]
    rows = [[] for _ in layouts]
    for sheet, x, y, w, h, i in packer.rect_list():
        part = problem['demands'][i]
        rows[sheet].append(i)
        layouts[sheet]['placements'].append(dict(name=part['name'], x=x, y=y, width=w-KERF,
                                                 height=h-KERF, rotated=w-KERF != part['width']))
    assert sorted(sum(rows, [])) == list(range(len(problem['demands'])))
    result = call(problem=problem, job=dict(problem=problem, layouts=layouts,
                  stock_indices=[0]*len(rows), demand_indices=rows))
    if 'ms' in result:
        result['ms'] += ms
    return result


def cnc(index):
    rng = Random(SEED + 10000 + index)
    ops = []
    for i in range(6 + index):
        x, y, length = rng.randrange(2300), rng.randrange(1080), rng.randrange(30, 121)
        ops.append(dict(tool=rng.randrange(3), start=[x, y], end=[x+length, y], distance=length,
                        after=[i-1] if i % 3 else []))
    machine = dict(rapid_per_minute=15000, change_seconds=[2, 8, 18][index % 3],
                   engage_seconds=.25, tools=[dict(feed_per_minute=f, clearance=0)
                                              for f in (1200, 1800, 2400)])

    def seconds(i, j):
        op = ops[j]
        move = dist(ops[i]['end'] if i >= 0 else (0, 0), op['start']) * 60 / machine['rapid_per_minute']
        change = machine['change_seconds'] if i >= 0 and ops[i]['tool'] != op['tool'] else 0
        cut = op['distance'] * 60 / machine['tools'][op['tool']]['feed_per_minute']
        return move + change + cut + machine['engage_seconds']

    costs = [[seconds(i, j) for j in range(len(ops))] for i in [*range(len(ops)), -1]]
    requires = [sum(1 << k for k in op['after']) for op in ops]

    @cache
    def optimum(remaining, last):
        if not remaining:
            return 0.
        return min(costs[last][i] + optimum(remaining ^ (1 << i), i)
                   for i, deps in enumerate(requires) if remaining & (1 << i) and not deps & remaining)

    return machine, ops, costs, optimum((1 << len(ops))-1, -1)


def cp_sat(ops, costs):
    # A dummy node starts an open route. Returning to it is free.
    n = len(ops)
    model = cp_model.CpModel()
    ranks = [model.new_int_var(1, n, '') for _ in ops]
    for j, op in enumerate(ops):
        for i in op['after']:
            model.add(ranks[i] < ranks[j])
    edges = {pair: model.new_bool_var('') for pair in permutations(range(-1, n), 2)}
    for (i, j), edge in edges.items():
        if j >= 0:
            model.add(ranks[j] == (ranks[i]+1 if i >= 0 else 1)).only_enforce_if(edge)
    model.add_circuit([(i+1, j+1, edge) for (i, j), edge in edges.items()])
    model.minimize(sum(round(costs[i][j]*1e6)*edge for (i,j), edge in edges.items() if j >= 0))
    solver = cp_model.CpSolver()
    solver.parameters.num_workers = 1
    solver.parameters.random_seed = SEED + n - 6
    solver.parameters.max_time_in_seconds = .15
    start = perf_counter()
    status = solver.solve(model)
    ms = (perf_counter() - start) * 1000
    if status == cp_model.UNKNOWN:
        return dict(failure='timeout')
    assert status in (cp_model.FEASIBLE, cp_model.OPTIMAL)
    return dict(ms=ms, order=sorted(range(n), key=lambda i: solver.value(ranks[i])))


def route(call, instance, peer):
    machine, ops, costs, optimum = instance
    result = cp_sat(ops, costs) if peer else call(machine=machine, ops=ops)
    if 'failure' in result:
        return result
    order = result.pop('order')
    assert sorted(order) == list(range(len(ops)))
    assert all(set(ops[i]['after']) <= set(order[:j]) for j, i in enumerate(order))
    seconds = sum(costs[i][j] for i, j in zip([-1] + order, order))
    assert seconds >= optimum - 1e-7
    if not peer:
        assert isclose(result['seconds'], seconds, abs_tol=1e-7)
    return dict(ms=result['ms'], seconds=seconds, optimum=optimum,
                optimal=int(isclose(seconds, optimum, rel_tol=0, abs_tol=1e-7)))


def benchmark(call, make, run):
    pairs = []
    completed = [0, 0]
    for index in range(12):
        job = make(index)
        samples = [[], []]
        for repeat in range(-1, 5):
            for peer in ((0, 1) if (index + repeat) % 2 else (1, 0)):
                result = run(call, job, peer)
                if repeat >= 0:
                    samples[peer].append(result)
        print(json.dumps(dict(suite=make.__name__, job=index+1, trials=samples)), flush=True)
        valid = [all('failure' not in r for r in runs) for runs in samples]
        for i, ok in enumerate(valid):
            completed[i] += ok
        if not all(valid):
            continue
        pairs.append([{key: median(r[key] for r in runs) for key in runs[0]} for runs in samples])
    assert pairs
    for name, rows, count in zip(('Cut Planning', 'reference'), zip(*pairs), completed):
        totals = {k: (median if k == 'ms' else sum)(r[k] for r in rows) for k in rows[0]}
        print(make.__name__, name, count, 'complete,', len(pairs), 'paired', totals, flush=True)


if __name__ == '__main__':
    if not __debug__:
        raise RuntimeError('Run with validation enabled')
    with Popen(['node', Path(__file__).with_suffix('.cjs')], stdin=PIPE, stdout=PIPE, text=True) as node:
        def call(**request):
            print(json.dumps(request), file=node.stdin, flush=True)
            return json.loads(node.stdout.readline())
        benchmark(call, plywood, saw)
        benchmark(call, cnc, route)
        node.stdin.close()
        assert node.wait() == 0
