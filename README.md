## CA Analytics


```
FA_HOME/
├── fa.exe
├── fa.db
├── static/
├── reports/
├── logs/
│   ├── fa.log
│   ├── jobrun-000102.log
│   └── jobrun-000101.log
├── jobs/
    ├── mas/
    │   ├── entry.R
    │   ├── app.R
    │   ├── report.qmd
    │   ├── script/
    │   ├── data/
    │   └── output/
    │       ├── sales.csv
    │       └── figures/
    └── sgx/
```


```
FA_JOB_DIR=/home/stli/stproj/trypy/ cargo run serve
command -v fa >/dev/null && eval "$(fa init bash)"
fa serve
fa watch
```


*How to use*   
1. `fa` + `static/` required to run.   
2. `FA_JOB_DIR` will populate its sub directory containing `entry.R`  or `entry.py` to db.    
2. Frontend Analytics page allows to manually register a job to db.    
3. `entry.R` or `entry.py` exit status determines if `run_id` is successful.    
3. `app.R or app.py` for each `job_id` spawn a process child.   
3. `report.qmd` render `index.html` to `reports/` for each `run_id`.    


*To be decided*  
- [x] `JobTriggerKind::Scheduled` and `JobStatusKind::Cancelled` in `job.rs` are not supported.   
- [ ] `tracing` logger is necesssary?   
- [ ] `fa.sh` exported env vars are not in use.    
- [ ] `install.sh` is on the way.   
- [ ] `examples/` is on the way.   


*Appendix*   
[fa: v4](https://github.com/stewartli/fa)       
[fa: v3](https://github.com/stewartli/fa3)        
[fa: v2](https://github.com/stewartli/fa2)       
[fa: v1](https://github.com/stewartli/faudit)           


