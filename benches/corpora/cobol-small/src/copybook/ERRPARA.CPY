      *    WHAT A PROGRAM DOES WHEN A FILE OR A TABLE FAILS IT.
       :TAG:-FAILED.
           DISPLAY 'STATUS ' :STATUS:.
           PERFORM :TAG:-STOPS.
       :TAG:-STOPS.
           MOVE 16 TO RETURN-CODE.
           GOBACK.
