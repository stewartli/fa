## Ca Analytics (fa)

**Project folder structure**

```
FA_HOME/
├── fa.exe
├── fa.db
├── static/
├── jobs/
│   ├── mas/
│   │   ├── entry.R
│   │   ├── report.qmd
│   │   ├── app.R
│   │   ├── data/
│   │   └── output/
│   │       ├── 20260119001_report.html
│   │       └── figures/
└── logs/
    ├── fa.log
    └── runs/
        ├── 101.log
        ├── 102.log
        └── 103.log
```


```
FA_JOB_DIR=/home/stli/stproj/trypy/ cargo run serve
command -v fa >/dev/null && eval "$(fa init bash)"


```


