"""Draw bench/plots/*.svg, the chart in the README, from the output of izc_benchmark in bench/silesia.csv."""
import csv, matplotlib
from pathlib import Path
matplotlib.use('svg')
import matplotlib.pyplot as plt

here = Path(__file__).parent; (here / 'plots').mkdir(exist_ok=True)
data = {}  # codec -> level -> ratio, compression MB/s, decompression GB/s
for row in csv.reader(line for line in open(here / 'silesia.csv') if line[0] != '#'):
    if ':' in row[0]: codec, level = row[0].split(':'); codec += '+' * (codec == 'misa77' and int(level) > 6); data.setdefault(codec, {})[int(level)] = float(row[1]), float(row[2]), float(row[3]) / 1000

themes = {'light': dict(surface='#ffffff', ink='#191919', soft='#666666', grid='#ededed', axis='#c2c2c2', rest='#a3a3a3', izc='#38a5f8', izcl='#1c68d2', izch='#0a2c70', zstd='#f47230', lz4='#00a383'),
          'dark': dict(surface='#0d1117', ink='#efefef', soft='#9c9c9c', grid='#1d2229', axis='#474747', rest='#6b737d', izc='#a6d8ff', izcl='#4a9df5', izch='#2a62d0', zstd='#e76624', lz4='#00a888')}
plt.rcParams.update({'font.family': ['Open Sans', 'DejaVu Sans'], 'font.size': 12, 'svg.hashsalt': 'izc'})

# Ratio against the speed in one column. Lines join levels in order.
def draw(ax, c, column, title, axis, ticks, limits, scale, labels):
    ax.set_facecolor(c['surface']); ax.grid(color=c['grid'], lw=1); ax.set_axisbelow(True); ax.tick_params(colors=c['soft'], length=0, pad=6)
    for side, spine in ax.spines.items(): spine.set_visible(side == 'bottom'); spine.set_color(c['axis'])
    ax.set_xscale(scale); ax.minorticks_off(); ax.set_xticks(ticks, [f'{t:,}' for t in ticks]); ax.set_xlim(limits); ax.set_ylim(1.35, 4.3); ax.set_yticks([1.5, 2, 2.5, 3, 3.5, 4])
    for codec, levels in data.items():
        main, strong = 'izc' in codec, codec in c; color = c.get(codec, c['rest'])
        ax.plot(*zip(*[(x[column], x[0]) for _, x in sorted(levels.items())]), color=color, lw=3 if main else 2 if strong else 1.4, marker='o', ms=8 if main else 6 if strong else 4.5, mec=c['surface'], mew=1, solid_capstyle='round', zorder=5 if main else 4 if strong else 3)
    for codec, text, x, y in labels: ax.text(x, y, text, color=c.get(codec, c['soft']), fontsize=17 if text == 'IZC' else 13 if codec in c else 11, fontweight='bold' if codec in c else 'normal', va='center', zorder=6)
    ax.set_xlabel(axis, color=c['soft'], labelpad=8); ax.set_ylabel('Compression ratio', color=c['soft'], labelpad=8); ax.set_title(title, color=c['ink'], fontsize=16, fontweight='bold', loc='left', x=-.07, pad=12)

for theme, c in themes.items():
    fig, (top, bottom) = plt.subplots(2, figsize=(9, 10), facecolor=c['surface']); fig.subplots_adjust(left=.075, right=.985, top=.96, bottom=.09, hspace=.34)
    draw(top, c, 2, 'Decompresses 2× as fast as LZ4, 3× as fast as Zstandard', 'Decompression, GB/s', range(0, 21, 2), (0, 20.5), 'linear',
         [('izc', 'IZC', 14.3, 3.2), ('izcl', 'IZC + light entropy', 9.65, 3.74), ('izch', 'IZC + entropy', 7.75, 4.14), ('zstd', 'Zstandard', 2.95, 3.4), ('lz4', 'LZ4', 8.6, 1.72), ('zxc', 'ZXC', 11.4, 2.42), ('misa77', 'misa77', 18.4, 2.44), ('misa77+', 'misa77 + entropy', 3.45, 3.9), ('brotli', 'Brotli', .45, 3.88)])
    draw(bottom, c, 1, 'Compresses faster than both, at any ratio', 'Compression, MB/s (log scale)', [5, 10, 20, 50, 100, 200, 500, 1000, 2000], (3.2, 3000), 'log',
         [('izc', 'IZC', 8, 3.24), ('izcl', 'IZC + light entropy', 24, 3.41), ('izch', 'IZC + entropy', 13.8, 4.13), ('zstd', 'Zstandard', 3.45, 3.86), ('lz4', 'LZ4', 24, 2.61), ('zxc', 'ZXC', 560, 1.9), ('misa77', 'misa77', 60, 2.43), ('misa77+', 'misa77 + entropy', 3.5, 4.18), ('brotli', 'Brotli', 255, 2.97)])
    fig.text(.5, .012, 'Silesia, one core of a Ryzen 9 9950X. Up and to the right is better. Each dot is a level.', color=c['soft'], fontsize=10.5, ha='center')
    fig.savefig(here / 'plots' / f'ratio-{theme}.svg', facecolor=c['surface'], metadata={'Date': None}); plt.close(fig)
